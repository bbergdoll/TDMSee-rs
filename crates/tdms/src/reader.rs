//! Window reads over the index.

use std::fs::File;
use std::path::{Path, PathBuf};

use memmap2::Mmap;

use crate::bytes::{load, Endian};
use crate::error::{Error, Result};
use crate::index::{FileIndex, IndexBuilder, Run, SegmentRecord, Slot};
use crate::model::{
    self, ChannelId, ChannelModel, ChannelWindow, FileModel, GroupModel, PALETTE_SIZE,
};
use crate::timestamp::Timestamp;
use crate::types::{extended_to_f64, DataType};

/// How much of the file to index before showing anything: the object list plus a
/// few hundred segments of samples in a typical appended log.
pub const HEAD_BUDGET: usize = 16 << 20;
/// Slice size for background completion, so channel reads can interleave.
pub const BACKGROUND_SLICE: usize = 512 << 20;

/// An open TDMS file. Opening indexes only the head of the file; the rest is
/// indexed on demand (when a read reaches past it) or by [`TdmsReader::advance`].
pub struct TdmsReader {
    path: PathBuf,
    builder: IndexBuilder,
}

impl TdmsReader {
    /// Opens a file and indexes its first [`HEAD_BUDGET`] bytes.
    pub fn open(path: impl AsRef<Path>, progress: &mut dyn FnMut(f64)) -> Result<Self> {
        Self::open_with_budget(path, HEAD_BUDGET, progress)
    }

    /// Opens a file and indexes at least its first `head_budget` bytes (and always at
    /// least one segment).
    pub fn open_with_budget(
        path: impl AsRef<Path>,
        head_budget: usize,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Self> {
        let mut reader = Self::open_unindexed(path)?;
        reader.builder.advance(head_budget, progress)?;
        Ok(reader)
    }

    /// Opens a file and indexes all of it, so every count is exact.
    pub fn open_complete(path: impl AsRef<Path>) -> Result<Self> {
        let mut reader = Self::open_unindexed(path)?;
        reader.builder.advance_to_end(&mut |_| {})?;
        Ok(reader)
    }

    fn open_unindexed(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path).map_err(|e| {
            Error::Io(format!(
                "Unable to open file at {}. Check file permissions and path. ({e})",
                path.display()
            ))
        })?;
        let len = file
            .metadata()
            .map_err(|e| {
                Error::Io(format!(
                    "Unable to read file size for {}. ({e})",
                    path.display()
                ))
            })?
            .len();
        if len <= crate::index::LEAD_IN_SIZE as u64 {
            return Err(Error::InvalidFormat);
        }
        // SAFETY: the map is read-only. As with any memory-mapped reader, another
        // process truncating the file while it is open is outside what we guard.
        let map = unsafe { Mmap::map(&file) }.map_err(|_| Error::AllocationFailure)?;
        Ok(Self {
            path,
            builder: IndexBuilder::new(map)?,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// True once the whole file has been indexed.
    pub fn is_complete(&self) -> bool {
        self.builder.is_complete
    }

    /// Fraction of the file indexed so far.
    pub fn indexed_fraction(&self) -> f64 {
        self.builder.position as f64 / self.builder.file_size() as f64
    }

    /// A problem that stopped indexing before the end of the file, if any.
    pub fn warning(&self) -> Option<&str> {
        self.builder.warning.as_deref()
    }

    /// Indexes up to `byte_budget` more bytes.
    pub fn advance(&mut self, byte_budget: usize, progress: &mut dyn FnMut(f64)) -> Result<()> {
        self.builder.advance(byte_budget, progress)
    }

    pub fn advance_to_end(&mut self, progress: &mut dyn FnMut(f64)) -> Result<()> {
        self.builder.advance_to_end(progress)
    }

    /// Number of segments indexed so far.
    pub fn segment_count(&self) -> usize {
        self.builder.index.segments.len()
    }

    /// Builds the app-level model. Channel identifiers are positions in the index, so
    /// they stay the same as indexing proceeds.
    pub fn file_model(&self) -> FileModel {
        let index = &self.builder.index;
        let mut groups: Vec<GroupModel> = index
            .group_order
            .iter()
            .map(|name| GroupModel {
                name: name.clone(),
                properties: index
                    .group_properties
                    .get(name)
                    .map(model::map_properties)
                    .unwrap_or_default(),
                channels: Vec::new(),
            })
            .collect();

        for (position, channel) in index.channels.iter().enumerate() {
            let (count, estimated) = self.builder.total_values(position);
            let props = &channel.properties;
            let model = ChannelModel {
                id: position,
                group: channel.group.clone(),
                name: channel.name.clone(),
                data_type: channel.data_type,
                unit: model::resolved_unit(props),
                description: props
                    .get("description")
                    .map(|v| v.to_string())
                    .filter(|d| !d.is_empty()),
                properties: model::map_properties(props),
                sample_rate: model::sample_rate(props),
                start_time: model::start_time(props),
                start_offset: model::start_offset(props),
                data_count: count,
                data_count_is_estimated: estimated,
                color_index: position % PALETTE_SIZE,
            };
            if let Some(group) = groups.iter_mut().find(|g| g.name == channel.group) {
                group.channels.push(model);
            }
        }

        let size_bytes = std::fs::metadata(&self.path)
            .map(|m| m.len())
            .unwrap_or(self.builder.file_size() as u64);
        FileModel {
            path: self.path.clone(),
            display_name: self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size_bytes,
            properties: model::map_properties(&index.file_properties),
            groups,
        }
    }

    /// Reads `[start, start + count)` of a channel. If the window runs past what has
    /// been indexed, the index is extended first.
    pub fn read_channel(
        &mut self,
        channel: ChannelId,
        start: usize,
        count: usize,
        progress: &mut dyn FnMut(f64),
    ) -> Result<ChannelWindow> {
        if channel >= self.builder.index.channels.len() {
            return Err(Error::ChannelNotFound);
        }
        let wanted_end = start.saturating_add(count);
        if !self.builder.is_complete
            && self.builder.index.channels[channel].total_values < wanted_end
        {
            self.builder.advance_until(channel, wanted_end, progress)?;
        }

        let index = &self.builder.index;
        let ch = &index.channels[channel];
        let available = count.min(ch.total_values.saturating_sub(start));
        let mut window = ChannelWindow {
            channel,
            start,
            ..Default::default()
        };
        if available == 0 {
            progress(1.0);
            return Ok(window);
        }

        let capacity_for = |data_type| {
            if ch.data_type == Some(data_type) {
                available
            } else {
                0
            }
        };
        let mut values = Vec::with_capacity(available);
        let mut strings = Vec::with_capacity(capacity_for(DataType::String));
        let mut timestamps = Vec::with_capacity(capacity_for(DataType::Timestamp));
        let scale = daqmx_scale(&ch.properties);
        gather_window(
            index,
            &ch.runs,
            channel,
            start,
            available,
            scale,
            &mut values,
            &mut strings,
            &mut timestamps,
            progress,
        );

        window.times = sample_times(model::sample_rate(&ch.properties), start, values.len());
        window.values = values;
        window.strings = (!strings.is_empty()).then_some(strings);
        window.timestamps = (!timestamps.is_empty()).then_some(timestamps);
        progress(1.0);
        Ok(window)
    }
}

/// DAQmx channels carry their linear scale in properties.
fn daqmx_scale(props: &crate::types::Properties) -> Option<(f64, f64)> {
    let number = |key: &str| props.get(key).and_then(|v| v.as_number());
    let slope =
        number("NI_Scale[1]_Linear_Slope").or_else(|| number("NI_Scale[0]_Linear_Slope"))?;
    let intercept = number("NI_Scale[1]_Linear_Y_Intercept")
        .or_else(|| number("NI_Scale[0]_Linear_Y_Intercept"))
        .unwrap_or(0.0);
    Some((slope, intercept))
}

fn sample_times(rate: Option<f64>, start: usize, count: usize) -> Option<Vec<f64>> {
    let rate = rate.filter(|r| *r > 0.0)?;
    if count == 0 {
        return None;
    }
    let interval = 1.0 / rate;
    Some((0..count).map(|i| (start + i) as f64 * interval).collect())
}

#[allow(clippy::too_many_arguments)]
fn gather_window(
    index: &FileIndex,
    runs: &[Run],
    channel: ChannelId,
    start: usize,
    count: usize,
    scale: Option<(f64, f64)>,
    values: &mut Vec<f64>,
    strings: &mut Vec<String>,
    timestamps: &mut Vec<Timestamp>,
    progress: &mut dyn FnMut(f64),
) {
    let end = start + count;
    let data: &[u8] = &index.map;
    let mut last_reported = 0.0;

    for run in runs {
        if run.values_before + run.total_values <= start {
            continue;
        }
        if run.values_before >= end {
            break;
        }
        if run.values_per_chunk == 0 {
            continue;
        }
        let layout = &index.layouts[run.layout];
        let Some(slot) = layout.slots.get(&channel) else {
            continue;
        };

        // Locate the chunk holding `start` inside this run, then walk forward.
        let first_value = start.max(run.values_before);
        let chunk_ordinal = (first_value - run.values_before) / run.values_per_chunk;
        let base_chunks = index.segments[run.first_segment].chunks_before;
        let mut segment_index =
            segment_containing(chunk_ordinal, run, &index.segments, base_chunks);

        while segment_index <= run.last_segment {
            let segment = &index.segments[segment_index];
            let chunks_before_segment = segment.chunks_before - base_chunks;
            let mut chunk = chunk_ordinal.saturating_sub(chunks_before_segment);
            while chunk < segment.chunk_count {
                let chunk_first_value =
                    run.values_before + (chunks_before_segment + chunk) * run.values_per_chunk;
                if chunk_first_value >= end {
                    return;
                }
                let low = start.saturating_sub(chunk_first_value);
                let high = run.values_per_chunk.min(end - chunk_first_value);
                if low < high {
                    let chunk_base =
                        segment.raw_start + chunk * layout.chunk_size + slot.offset_in_chunk;
                    let before = values.len();
                    gather(
                        data,
                        slot,
                        chunk_base,
                        low,
                        high,
                        run.values_per_chunk,
                        values,
                        strings,
                        timestamps,
                    );
                    if slot.is_daqmx {
                        if let Some((slope, intercept)) = scale {
                            for v in &mut values[before..] {
                                *v = *v * slope + intercept;
                            }
                        }
                    }
                    let fraction = values.len() as f64 / count as f64;
                    if fraction - last_reported >= 0.02 {
                        last_reported = fraction;
                        progress(fraction.min(0.99));
                    }
                }
                chunk += 1;
            }
            segment_index += 1;
        }
    }
}

/// Binary search over a run's segments for the one holding a chunk ordinal.
fn segment_containing(
    chunk_ordinal: usize,
    run: &Run,
    segments: &[SegmentRecord],
    base: usize,
) -> usize {
    let (mut low, mut high) = (run.first_segment, run.last_segment);
    while low < high {
        let middle = (low + high).div_ceil(2);
        if segments[middle].chunks_before - base <= chunk_ordinal {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

#[allow(clippy::too_many_arguments)]
fn gather(
    data: &[u8],
    slot: &Slot,
    chunk_base: usize,
    low: usize,
    high: usize,
    values_per_chunk: usize,
    values: &mut Vec<f64>,
    strings: &mut Vec<String>,
    timestamps: &mut Vec<Timestamp>,
) {
    let count = high - low;
    if slot.data_type == DataType::String {
        gather_strings(
            data,
            slot,
            chunk_base,
            low,
            high,
            values_per_chunk,
            values,
            strings,
        );
        return;
    }
    let size = slot.data_type.size();
    let stride = slot.stride;
    if stride == 0 || size == 0 {
        values.extend(std::iter::repeat_n(0.0, count));
        return;
    }
    let first = chunk_base + low * stride;
    let last_end = chunk_base + (high - 1) * stride + size;
    if last_end > data.len() {
        return;
    }
    let big = slot.endian == Endian::Big;
    let at = |i: usize| first + i * stride;

    macro_rules! num {
        ($t:ty) => {{
            const N: usize = std::mem::size_of::<$t>();
            values.extend((0..count).map(|i| {
                let b = load::<N>(data, at(i));
                (if big {
                    <$t>::from_be_bytes(b)
                } else {
                    <$t>::from_le_bytes(b)
                }) as f64
            }))
        }};
    }

    match slot.data_type {
        DataType::F64 | DataType::F64Unit => num!(f64),
        DataType::F32 | DataType::F32Unit => num!(f32),
        DataType::I8 => num!(i8),
        DataType::U8 => num!(u8),
        DataType::I16 => num!(i16),
        DataType::U16 => num!(u16),
        DataType::I32 => num!(i32),
        DataType::U32 => num!(u32),
        DataType::I64 => num!(i64),
        DataType::U64 => num!(u64),
        DataType::Boolean => values.extend((0..count).map(|i| (data[at(i)] != 0) as u8 as f64)),
        DataType::Timestamp => {
            for i in 0..count {
                let (a, b) = (load::<8>(data, at(i)), load::<8>(data, at(i) + 8));
                let ts = if big {
                    Timestamp::new(i64::from_be_bytes(a), u64::from_be_bytes(b))
                } else {
                    Timestamp::new(i64::from_le_bytes(b), u64::from_le_bytes(a))
                };
                values.push(ts.unix_seconds());
                timestamps.push(ts);
            }
        }
        // Complex values plot by their real part.
        DataType::ComplexF32 => num!(f32),
        DataType::ComplexF64 => num!(f64),
        DataType::Extended | DataType::ExtendedUnit => {
            let endian = slot.endian;
            values.extend((0..count).map(|i| extended_to_f64(&data[at(i)..at(i) + 16], endian)))
        }
        DataType::Void | DataType::String | DataType::Other(_) => {
            values.extend(std::iter::repeat_n(0.0, count))
        }
    }

    if let Some(bit) = slot.bit {
        let start = values.len() - count;
        for v in &mut values[start..] {
            *v = ((*v as u64 >> bit) & 1) as f64;
        }
    }
}

/// A string block is `values_per_chunk` u32 end-offsets followed by UTF-8 bytes.
#[allow(clippy::too_many_arguments)]
fn gather_strings(
    data: &[u8],
    slot: &Slot,
    chunk_base: usize,
    low: usize,
    high: usize,
    values_per_chunk: usize,
    values: &mut Vec<f64>,
    strings: &mut Vec<String>,
) {
    let table_end = chunk_base + 4 * values_per_chunk;
    if table_end > data.len() {
        return;
    }
    let big = slot.endian == Endian::Big;
    let offset = |i: usize| {
        let b = load::<4>(data, chunk_base + 4 * i);
        (if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        }) as usize
    };
    for i in low..high {
        let start = if i == 0 { 0 } else { offset(i - 1) };
        let end = offset(i);
        let text = if end >= start && table_end + end <= data.len() {
            String::from_utf8_lossy(&data[table_end + start..table_end + end]).into_owned()
        } else {
            String::new()
        };
        strings.push(text);
        values.push(0.0);
    }
}
