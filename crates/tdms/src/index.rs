//! Index pass: walks segment lead-ins and object lists, skipping raw data, and
//! records where every value lives.
//!
//! The index stores one shared *layout* per distinct object list plus one small
//! record per segment, so a value's byte address is arithmetic rather than a search,
//! and a log with tens of thousands of appended segments indexes in a few megabytes
//! whatever its channel count. The walk is resumable: opening indexes only a head
//! slice of the file, and the rest is filled in on demand or in the background.

use std::collections::HashMap;

use memmap2::Mmap;

use crate::bytes::{load, Cursor, Endian};
use crate::error::{Error, Result};
use crate::path;
use crate::types::{DataType, Properties, PropertyValue};

pub(crate) const LEAD_IN_SIZE: usize = 28;
const TAG: &[u8; 4] = b"TDSm";
const UNKNOWN_SEGMENT_LENGTH: u64 = u64::MAX;

// Table of contents bits. The mask itself is always little-endian.
const TOC_META_DATA: u32 = 1 << 1;
const TOC_NEW_OBJECT_LIST: u32 = 1 << 2;
const TOC_RAW_DATA: u32 = 1 << 3;
const TOC_INTERLEAVED: u32 = 1 << 5;
const TOC_BIG_ENDIAN: u32 = 1 << 6;

// Raw data index headers.
const NO_RAW_DATA: u32 = 0xFFFF_FFFF;
const SAME_AS_PREVIOUS: u32 = 0x0000_0000;
// DAQmx headers as the spec writes them and as they read back in practice.
const DAQMX_FORMAT_CHANGING: [u32; 2] = [0x6912_0000, 0x0000_1269];
const DAQMX_DIGITAL_LINE: [u32; 2] = [0x6913_0000, 0x0000_126A];

/// Where one channel's values sit inside a chunk of a given layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    pub offset_in_chunk: usize,
    pub stride: usize,
    pub values_per_chunk: usize,
    pub data_type: DataType,
    pub endian: Endian,
    /// DAQmx digital line scalers address a single bit.
    pub bit: Option<u8>,
    pub is_daqmx: bool,
}

/// One distinct object list, shared by every segment written with it.
pub(crate) struct Layout {
    pub chunk_size: usize,
    pub slots: HashMap<usize, Slot>,
}

pub(crate) struct SegmentRecord {
    pub raw_start: usize,
    pub chunk_count: usize,
    /// Chunks in all preceding records; lets a value be located by binary search.
    pub chunks_before: usize,
}

/// A maximal run of consecutive segments that share a layout and hold this channel.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub layout: usize,
    pub first_segment: usize,
    pub last_segment: usize,
    pub values_per_chunk: usize,
    /// Channel-local index of the run's first value.
    pub values_before: usize,
    pub total_values: usize,
}

pub(crate) struct IndexedChannel {
    pub group: String,
    pub name: String,
    pub data_type: Option<DataType>,
    pub properties: Properties,
    pub runs: Vec<Run>,
    pub total_values: usize,
}

#[derive(Clone, Copy)]
enum ObjectKind {
    Root,
    Group,
    Channel(usize),
}

/// Raw data index carried between segments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RawIndex {
    data_type: DataType,
    value_count: usize,
    /// Bytes this object contributes to one chunk (for strings the whole block,
    /// offset table included).
    chunk_bytes: usize,
    daqmx: Option<Daqmx>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Daqmx {
    /// Byte offset of this scaler within a row of its raw buffer.
    offset: usize,
    /// Row width of the raw buffer.
    stride: usize,
    /// Where the raw buffer starts within the chunk.
    buffer_start: usize,
    /// Bytes per chunk across all raw buffers.
    chunk_bytes: usize,
    bit: Option<u8>,
}

/// One object as declared by a metadata block.
#[derive(Clone)]
struct Declared {
    object: usize,
    entry: Option<RawIndex>,
    same_as_previous: bool,
}

/// A metadata block that has been parsed already. Appended logs re-declare the same
/// one or two blocks forever, so replaying a parsed block costs a byte comparison.
struct ParsedMetadata {
    offset: usize,
    length: usize,
    toc: u32,
    new_object_list: bool,
    objects: Vec<Declared>,
}

#[derive(Clone, Copy)]
struct LayoutInfo {
    chunk_size: usize,
    layout: usize,
    interleaved: bool,
    endian: Endian,
}

#[derive(PartialEq, Eq, Hash)]
struct LayoutKey {
    chunk_size: usize,
    interleaved: bool,
    big_endian: bool,
    partial_bytes: Option<usize>,
    entries: Vec<(Option<usize>, RawIndex)>,
}

/// Everything a window read needs: the map, the layouts, the segment records and
/// the per-channel runs into them.
pub(crate) struct FileIndex {
    pub map: Mmap,
    pub file_properties: Properties,
    pub group_order: Vec<String>,
    pub group_properties: HashMap<String, Properties>,
    pub channels: Vec<IndexedChannel>,
    pub layouts: Vec<Layout>,
    pub segments: Vec<SegmentRecord>,
    object_ids: HashMap<String, usize>,
    objects: Vec<ObjectKind>,
    channel_ids: HashMap<(String, String), usize>,
}

impl FileIndex {
    fn object_id(&mut self, path_text: &str) -> usize {
        if let Some(&id) = self.object_ids.get(path_text) {
            return id;
        }
        let kind = match path::split(path_text) {
            (None, _) => ObjectKind::Root,
            (Some(group), channel) => {
                if !self.group_properties.contains_key(&group) {
                    self.group_properties
                        .insert(group.clone(), Properties::default());
                    self.group_order.push(group.clone());
                }
                match channel {
                    None => ObjectKind::Group,
                    Some(name) => {
                        let key = (group.clone(), name.clone());
                        let index = *self.channel_ids.entry(key).or_insert_with(|| {
                            self.channels.push(IndexedChannel {
                                group,
                                name,
                                data_type: None,
                                properties: Properties::default(),
                                runs: Vec::new(),
                                total_values: 0,
                            });
                            self.channels.len() - 1
                        });
                        ObjectKind::Channel(index)
                    }
                }
            }
        };
        let id = self.objects.len();
        self.objects.push(kind);
        self.object_ids.insert(path_text.to_owned(), id);
        id
    }

    fn channel_of(&self, object: usize) -> Option<usize> {
        match self.objects[object] {
            ObjectKind::Channel(index) => Some(index),
            _ => None,
        }
    }

    fn merge_properties(
        &mut self,
        object: usize,
        path_text: &str,
        props: Vec<(String, PropertyValue)>,
    ) {
        if props.is_empty() {
            return;
        }
        match self.objects[object] {
            ObjectKind::Root => self.file_properties.merge(props),
            ObjectKind::Group => {
                if let (Some(group), _) = path::split(path_text) {
                    self.group_properties.entry(group).or_default().merge(props);
                }
            }
            ObjectKind::Channel(index) => self.channels[index].properties.merge(props),
        }
    }
}

pub(crate) struct IndexBuilder {
    pub index: FileIndex,
    file_size: usize,
    /// True once the walk has reached the end of the file (or the last usable segment).
    pub is_complete: bool,
    /// Next file position to parse.
    pub position: usize,
    /// A problem that stopped the walk early; what was indexed before it is kept.
    pub warning: Option<String>,

    raw_index: Vec<Option<RawIndex>>,
    /// The current object list: (object, has raw data in this segment), in chunk order.
    ordered: Vec<(usize, bool)>,
    ordered_position: HashMap<usize, usize>,
    layout_cache: HashMap<LayoutKey, usize>,
    chunks_before: usize,
    metadata_blocks: Vec<ParsedMetadata>,
    metadata_by_hash: HashMap<u64, Vec<usize>>,
    layout_by_metadata: HashMap<usize, LayoutInfo>,
    current_layout: Option<LayoutInfo>,
    current_metadata: Option<usize>,
    prefetched_to: usize,
}

const PREFETCH_WINDOW: usize = 64 << 20;

impl IndexBuilder {
    pub fn new(map: Mmap) -> Result<Self> {
        let file_size = map.len();
        if file_size <= LEAD_IN_SIZE || &map[..4] != TAG {
            return Err(Error::InvalidFormat);
        }
        Ok(Self {
            index: FileIndex {
                map,
                file_properties: Properties::default(),
                group_order: Vec::new(),
                group_properties: HashMap::new(),
                channels: Vec::new(),
                layouts: Vec::new(),
                segments: Vec::new(),
                object_ids: HashMap::new(),
                objects: Vec::new(),
                channel_ids: HashMap::new(),
            },
            file_size,
            is_complete: false,
            position: 0,
            warning: None,
            raw_index: Vec::new(),
            ordered: Vec::new(),
            ordered_position: HashMap::new(),
            layout_cache: HashMap::new(),
            chunks_before: 0,
            metadata_blocks: Vec::new(),
            metadata_by_hash: HashMap::new(),
            layout_by_metadata: HashMap::new(),
            current_layout: None,
            current_metadata: None,
            prefetched_to: 0,
        })
    }

    pub fn file_size(&self) -> usize {
        self.file_size
    }

    /// Walks at most `byte_budget` bytes further (always at least one segment).
    pub fn advance(&mut self, byte_budget: usize, progress: &mut dyn FnMut(f64)) -> Result<()> {
        let limit = self.position.saturating_add(byte_budget.max(1));
        self.walk(progress, |b| b.position < limit)
    }

    /// Walks until a channel holds at least `values` values, or the file ends.
    pub fn advance_until(
        &mut self,
        channel: usize,
        values: usize,
        progress: &mut dyn FnMut(f64),
    ) -> Result<()> {
        if channel >= self.index.channels.len() {
            return Ok(());
        }
        self.walk(progress, |b| {
            b.index.channels[channel].total_values < values
        })
    }

    pub fn advance_to_end(&mut self, progress: &mut dyn FnMut(f64)) -> Result<()> {
        self.walk(progress, |_| true)
    }

    fn walk(
        &mut self,
        progress: &mut dyn FnMut(f64),
        keep_going: impl Fn(&Self) -> bool,
    ) -> Result<()> {
        if self.is_complete {
            return Ok(());
        }
        self.advise_sequential();
        let mut last_reported = self.position as f64 / self.file_size as f64;
        let mut result = Ok(());
        loop {
            match self.step() {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    // A bad segment after good ones: keep what was indexed, as a reader
                    // of a log cut short by a crash would want.
                    if self.index.segments.is_empty() && self.index.channels.is_empty() {
                        result = Err(error);
                    } else {
                        self.warning = Some(format!(
                            "Stopped indexing at byte {}: {error}",
                            self.position
                        ));
                    }
                    self.is_complete = true;
                    break;
                }
            }
            let fraction = self.position as f64 / self.file_size as f64;
            if fraction - last_reported >= 0.01 {
                last_reported = fraction;
                progress(fraction);
            }
            if self.is_complete || !keep_going(self) {
                break;
            }
        }
        self.advise_random();
        result
    }

    /// Total values for a channel: exact once the walk is complete, otherwise what
    /// has been indexed scaled up by the share of the file still unread.
    pub fn total_values(&self, channel: usize) -> (usize, bool) {
        let Some(ch) = self.index.channels.get(channel) else {
            return (0, false);
        };
        let indexed = ch.total_values;
        if self.is_complete || self.position == 0 || self.position >= self.file_size {
            return (indexed, false);
        }
        let scale = self.file_size as f64 / self.position as f64;
        let estimate = (indexed as f64 * scale).round() as usize;
        (estimate.max(indexed), true)
    }

    // MARK: memory advice

    fn advise_sequential(&self) {
        #[cfg(unix)]
        let _ = self.index.map.advise(memmap2::Advice::Sequential);
    }

    fn advise_random(&self) {
        #[cfg(unix)]
        let _ = self.index.map.advise(memmap2::Advice::Random);
    }

    fn prefetch(&mut self) {
        if self.position + PREFETCH_WINDOW / 2 > self.prefetched_to
            && self.prefetched_to < self.file_size
        {
            #[cfg(unix)]
            {
                let len = PREFETCH_WINDOW.min(self.file_size - self.prefetched_to);
                let _ =
                    self.index
                        .map
                        .advise_range(memmap2::Advice::WillNeed, self.prefetched_to, len);
            }
            self.prefetched_to += PREFETCH_WINDOW;
        }
    }

    /// Parses one segment. Returns false when there is nothing left to read.
    fn step(&mut self) -> Result<bool> {
        if self.is_complete {
            return Ok(false);
        }
        let position = self.position;
        let file_size = self.file_size;
        if position + LEAD_IN_SIZE > file_size {
            self.is_complete = true;
            return Ok(false);
        }
        self.prefetch();

        if &self.index.map[position..position + 4] != TAG {
            // Trailing garbage after the last complete segment: keep what we have.
            self.is_complete = true;
            return Ok(false);
        }

        let toc = u32::from_le_bytes(load(&self.index.map, position + 4));
        let endian = if toc & TOC_BIG_ENDIAN != 0 {
            Endian::Big
        } else {
            Endian::Little
        };
        let mut lead = Cursor::new(&self.index.map, file_size, position + 8, endian);
        let _version = lead.u32()?; // 4712/4713 in practice; not worth refusing on
        let next_segment_offset = lead.u64()?;
        let raw_data_offset = lead.u64()?;

        let lead_in_end = position + LEAD_IN_SIZE;
        // A segment whose length is unknown (the writer crashed) or runs past EOF is
        // incomplete: its last chunk may be short.
        let mut incomplete = next_segment_offset == UNKNOWN_SEGMENT_LENGTH;
        let mut segment_end = file_size;
        if !incomplete {
            match usize::try_from(next_segment_offset)
                .ok()
                .and_then(|n| lead_in_end.checked_add(n))
            {
                Some(end) if end <= file_size => segment_end = end,
                _ => incomplete = true,
            }
        }
        let raw_start = usize::try_from(raw_data_offset)
            .ok()
            .and_then(|n| lead_in_end.checked_add(n))
            .filter(|&start| start <= file_size)
            .ok_or(Error::CorruptedData)?;

        if toc & TOC_META_DATA != 0 {
            let metadata_length = raw_start - lead_in_end;
            let new_object_list = toc & TOC_NEW_OBJECT_LIST != 0;
            let mut metadata_id = None;

            if metadata_length > 0 {
                let bytes = &self.index.map[lead_in_end..raw_start];
                let hash = fnv1a(bytes);
                if let Some(candidates) = self.metadata_by_hash.get(&hash) {
                    metadata_id = candidates.iter().copied().find(|&c| {
                        let block = &self.metadata_blocks[c];
                        block.length == metadata_length
                            && block.toc == toc
                            && self.index.map[block.offset..block.offset + block.length] == *bytes
                    });
                }
                match metadata_id {
                    Some(known) => {
                        // Identical bytes declare identical objects; their properties
                        // were merged the first time round.
                        let objects = std::mem::take(&mut self.metadata_blocks[known].objects);
                        self.apply(new_object_list, &objects);
                        self.metadata_blocks[known].objects = objects;
                    }
                    None => {
                        let objects = self.read_metadata(lead_in_end, segment_end, endian)?;
                        self.apply(new_object_list, &objects);
                        self.metadata_blocks.push(ParsedMetadata {
                            offset: lead_in_end,
                            length: metadata_length,
                            toc,
                            new_object_list,
                            objects,
                        });
                        let id = self.metadata_blocks.len() - 1;
                        self.metadata_by_hash.entry(hash).or_default().push(id);
                        metadata_id = Some(id);
                    }
                }
            } else {
                let objects = self.read_metadata(lead_in_end, segment_end, endian)?;
                self.apply(new_object_list, &objects);
            }

            self.current_metadata = metadata_id;
            // A cached layout is only reusable when this block defines the whole list.
            self.current_layout = if new_object_list {
                metadata_id.and_then(|id| self.layout_by_metadata.get(&id).copied())
            } else {
                None
            };
        }

        if toc & TOC_RAW_DATA != 0 && self.ordered.iter().any(|&(_, has)| has) {
            let interleaved = toc & TOC_INTERLEAVED != 0;
            let raw_size = segment_end.saturating_sub(raw_start);

            match self.current_layout {
                Some(cached)
                    if !incomplete
                        && cached.interleaved == interleaved
                        && cached.endian == endian
                        && cached.chunk_size > 0
                        && raw_size / cached.chunk_size > 0 =>
                {
                    // Same object list as the previous segment: no layout work at all.
                    self.append_segment(cached.layout, raw_start, raw_size / cached.chunk_size);
                }
                _ => {
                    match self.add_segment(raw_start, raw_size, interleaved, endian, incomplete)? {
                        Some((chunk_size, layout)) => {
                            let info = LayoutInfo {
                                chunk_size,
                                layout,
                                interleaved,
                                endian,
                            };
                            self.current_layout = Some(info);
                            if let Some(id) = self.current_metadata {
                                let block = &self.metadata_blocks[id];
                                if block.new_object_list
                                    && block.objects.iter().all(|o| !o.same_as_previous)
                                {
                                    self.layout_by_metadata.insert(id, info);
                                }
                            }
                        }
                        None => self.current_layout = None,
                    }
                }
            }
        }

        if incomplete || segment_end <= position {
            self.position = segment_end.min(file_size);
            self.is_complete = true;
            return Ok(false);
        }
        self.position = segment_end;
        if self.position + LEAD_IN_SIZE > file_size {
            self.is_complete = true;
        }
        Ok(true)
    }

    // MARK: metadata

    /// Applies a metadata block to the current object list. Objects keep their place
    /// in the list; one declared without raw data stays listed but carries none.
    fn apply(&mut self, new_object_list: bool, objects: &[Declared]) {
        if new_object_list {
            self.ordered.clear();
            self.ordered_position.clear();
        }
        for object in objects {
            if self.raw_index.len() <= object.object {
                self.raw_index.resize(object.object + 1, None);
            }
            if let Some(entry) = object.entry {
                self.raw_index[object.object] = Some(entry);
            }
            let has_data = object.entry.is_some()
                || (object.same_as_previous && self.raw_index[object.object].is_some());
            match self.ordered_position.get(&object.object) {
                Some(&at) => self.ordered[at].1 = has_data,
                None => {
                    self.ordered_position
                        .insert(object.object, self.ordered.len());
                    self.ordered.push((object.object, has_data));
                }
            }
        }
    }

    fn read_metadata(
        &mut self,
        start: usize,
        limit: usize,
        endian: Endian,
    ) -> Result<Vec<Declared>> {
        let map = &self.index.map;
        let mut cursor = Cursor::new(map, limit, start, endian);
        let object_count = cursor.u32()? as usize;
        if object_count >= 10_000_000 {
            return Err(Error::CorruptedData);
        }
        let mut parsed = Vec::with_capacity(object_count.min(65_536));
        for _ in 0..object_count {
            let path_text = cursor.string()?;
            let header = cursor.u32()?;
            let mut same_as_previous = false;
            let mut entry = None;
            match header {
                NO_RAW_DATA => {}
                SAME_AS_PREVIOUS => same_as_previous = true,
                h if DAQMX_FORMAT_CHANGING.contains(&h) => {
                    entry = Some(read_daqmx_index(&mut cursor, false)?)
                }
                h if DAQMX_DIGITAL_LINE.contains(&h) => {
                    entry = Some(read_daqmx_index(&mut cursor, true)?)
                }
                _ => {
                    let data_type = DataType::from_code(cursor.u32()?);
                    let dimension = cursor.u32()?;
                    let value_count = clamp_usize(cursor.u64()?);
                    if dimension != 1 {
                        return Err(Error::CorruptedData);
                    }
                    let chunk_bytes = if data_type == DataType::String {
                        clamp_usize(cursor.u64()?)
                    } else {
                        let size = data_type.size();
                        if size == 0 && value_count > 0 {
                            return Err(Error::CorruptedData);
                        }
                        size.checked_mul(value_count).ok_or(Error::CorruptedData)?
                    };
                    entry = Some(RawIndex {
                        data_type,
                        value_count,
                        chunk_bytes,
                        daqmx: None,
                    });
                }
            }
            let properties = read_properties(&mut cursor)?;
            parsed.push((path_text, entry, same_as_previous, properties));
        }

        let mut declared = Vec::with_capacity(parsed.len());
        for (path_text, entry, same_as_previous, properties) in parsed {
            let object = self.index.object_id(&path_text);
            self.index.merge_properties(object, &path_text, properties);
            // A channel declared with zero values still has a type worth showing.
            if let (Some(raw), Some(channel)) = (entry, self.index.channel_of(object)) {
                self.index.channels[channel]
                    .data_type
                    .get_or_insert(raw.data_type);
            }
            declared.push(Declared {
                object,
                entry,
                same_as_previous,
            });
        }
        Ok(declared)
    }

    // MARK: raw data layout

    fn add_segment(
        &mut self,
        raw_start: usize,
        raw_size: usize,
        interleaved: bool,
        endian: Endian,
        incomplete: bool,
    ) -> Result<Option<(usize, usize)>> {
        let mut entries: Vec<(usize, RawIndex)> = Vec::with_capacity(self.ordered.len());
        for &(object, has_data) in &self.ordered {
            if !has_data {
                continue;
            }
            let raw = self.raw_index[object].ok_or(Error::CorruptedData)?;
            entries.push((object, raw));
        }

        // DAQmx channels share raw buffers, so the DAQmx part of a chunk is counted once.
        let mut chunk_size = 0usize;
        let mut daqmx_bytes = 0usize;
        for (_, raw) in &entries {
            match raw.daqmx {
                Some(d) => daqmx_bytes = daqmx_bytes.max(d.chunk_bytes),
                None => chunk_size += raw.chunk_bytes,
            }
        }
        chunk_size += daqmx_bytes;
        if chunk_size == 0 {
            return Ok(None);
        }

        let full_chunks = raw_size / chunk_size;
        // Only trust a short tail when the segment is known to be incomplete; in a
        // well-formed segment a non-multiple size means something else is wrong.
        let remainder = if incomplete { raw_size % chunk_size } else { 0 };
        // Interleaved: one row per sample holding one value from every channel.
        let row_size: usize = entries.iter().map(|(_, r)| r.data_type.size()).sum();

        let mut used = None;
        if full_chunks > 0 {
            let layout = self.layout_for(&entries, chunk_size, row_size, interleaved, endian, None);
            self.append_segment(layout, raw_start, full_chunks);
            used = Some((chunk_size, layout));
        }
        if remainder > 0 && !interleaved {
            // Short final chunk: each channel keeps whatever whole values reached disk.
            let layout = self.layout_for(
                &entries,
                remainder,
                row_size,
                false,
                endian,
                Some(remainder),
            );
            if !self.index.layouts[layout].slots.is_empty() {
                self.append_segment(layout, raw_start + full_chunks * chunk_size, 1);
            }
        }
        Ok(used)
    }

    /// Builds (or reuses) the layout for an object list, so a file with 100k
    /// segments written with one list holds one layout, not 100k.
    fn layout_for(
        &mut self,
        entries: &[(usize, RawIndex)],
        chunk_size: usize,
        row_size: usize,
        interleaved: bool,
        endian: Endian,
        partial_bytes: Option<usize>,
    ) -> usize {
        let key = LayoutKey {
            chunk_size,
            interleaved,
            big_endian: endian == Endian::Big,
            partial_bytes,
            entries: entries
                .iter()
                .map(|&(o, r)| (self.index.channel_of(o), r))
                .collect(),
        };
        if let Some(&existing) = self.layout_cache.get(&key) {
            return existing;
        }

        let mut slots = HashMap::new();
        let mut offset_in_chunk = 0usize;
        let mut offset_in_row = 0usize;
        let mut remaining = partial_bytes.unwrap_or(0) as isize;

        for &(object, raw) in entries {
            let element_size = raw.data_type.size();
            let slot = if let Some(d) = raw.daqmx {
                let mut values = raw.value_count;
                if let Some(partial) = partial_bytes {
                    // A short DAQmx chunk holds whole rows of the first buffer only.
                    let rows = partial.saturating_sub(d.buffer_start) / d.stride.max(1);
                    values = values.min(rows);
                }
                Slot {
                    offset_in_chunk: d.buffer_start + d.offset,
                    stride: d.stride,
                    values_per_chunk: values,
                    data_type: raw.data_type,
                    endian,
                    bit: d.bit,
                    is_daqmx: true,
                }
            } else if interleaved {
                Slot {
                    offset_in_chunk: offset_in_row,
                    stride: row_size,
                    values_per_chunk: raw.value_count,
                    data_type: raw.data_type,
                    endian,
                    bit: None,
                    is_daqmx: false,
                }
            } else {
                let mut values = raw.value_count;
                if partial_bytes.is_some() {
                    // Contiguous tail: hand each channel its block until the bytes run out.
                    let available = (raw.chunk_bytes as isize).min(remaining.max(0)) as usize;
                    remaining -= raw.chunk_bytes as isize;
                    values = available.checked_div(element_size).unwrap_or(0);
                    if raw.data_type == DataType::String {
                        values = 0; // a half-written string block is not worth guessing at
                    }
                }
                Slot {
                    offset_in_chunk,
                    stride: element_size,
                    values_per_chunk: values,
                    data_type: raw.data_type,
                    endian,
                    bit: None,
                    is_daqmx: false,
                }
            };
            if let Some(channel) = self.index.channel_of(object) {
                if slot.values_per_chunk > 0 {
                    slots.insert(channel, slot);
                }
            }
            if raw.daqmx.is_none() {
                offset_in_chunk += raw.chunk_bytes;
            }
            offset_in_row += element_size;
        }

        self.index.layouts.push(Layout { chunk_size, slots });
        let id = self.index.layouts.len() - 1;
        self.layout_cache.insert(key, id);
        id
    }

    fn append_segment(&mut self, layout: usize, raw_start: usize, chunk_count: usize) {
        let index = &mut self.index;
        let segment = index.segments.len();
        index.segments.push(SegmentRecord {
            raw_start,
            chunk_count,
            chunks_before: self.chunks_before,
        });
        self.chunks_before += chunk_count;

        for (&channel_index, slot) in &index.layouts[layout].slots {
            let channel = &mut index.channels[channel_index];
            channel.data_type.get_or_insert(slot.data_type);
            let added = chunk_count * slot.values_per_chunk;
            // Extend the previous run when this segment continues it, so one layout
            // repeated across every segment stays a single run.
            match channel.runs.last_mut() {
                Some(last)
                    if last.layout == layout
                        && last.last_segment + 1 == segment
                        && last.values_per_chunk == slot.values_per_chunk =>
                {
                    last.last_segment = segment;
                    last.total_values += added;
                }
                _ => channel.runs.push(Run {
                    layout,
                    first_segment: segment,
                    last_segment: segment,
                    values_per_chunk: slot.values_per_chunk,
                    values_before: channel.total_values,
                    total_values: added,
                }),
            }
            channel.total_values += added;
        }
    }
}

fn clamp_usize(v: u64) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

fn read_properties(cursor: &mut Cursor<'_>) -> Result<Vec<(String, PropertyValue)>> {
    let count = cursor.u32()? as usize;
    if count >= 10_000_000 {
        return Err(Error::CorruptedData);
    }
    let mut properties = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let name = cursor.string()?;
        let code = cursor.u32()?;
        properties.push((name, PropertyValue::read(cursor, code)?));
    }
    Ok(properties)
}

/// DAQmx raw data index: value count, then the scalers, then the width of each raw
/// buffer. A channel's values sit at the scaler's offset within a row of its buffer,
/// so the same arithmetic as interleaved data applies. Like the Swift reader, the
/// first scaler supplies the channel's values.
fn read_daqmx_index(cursor: &mut Cursor<'_>, digital_line: bool) -> Result<RawIndex> {
    let _type = cursor.u32()?; // 0xFFFFFFFF for DAQmx raw data
    let dimension = cursor.u32()?;
    let value_count = clamp_usize(cursor.u64()?);
    if dimension != 1 {
        return Err(Error::CorruptedData);
    }
    let scaler_count = cursor.u32()? as usize;
    if scaler_count >= 1_000_000 {
        return Err(Error::CorruptedData);
    }
    let mut first = None;
    for _ in 0..scaler_count {
        let data_type = DataType::from_daqmx_code(cursor.u32()?);
        let buffer = cursor.u32()? as usize;
        let offset = cursor.u32()? as usize;
        if digital_line {
            cursor.u8()?; // sample format bitmap
        } else {
            cursor.u32()?;
        }
        cursor.u32()?; // scale id
        if first.is_none() {
            first = Some((data_type, buffer, offset));
        }
    }
    let width_count = cursor.u32()? as usize;
    if width_count >= 1_000_000 {
        return Err(Error::CorruptedData);
    }
    let mut widths = Vec::with_capacity(width_count);
    for _ in 0..width_count {
        widths.push(cursor.u32()? as usize);
    }

    let (data_type, buffer, raw_offset) = first.unwrap_or((DataType::Void, 0, 0));
    let stride = widths.get(buffer).or(widths.first()).copied().unwrap_or(0);
    let buffer_start: usize = widths.iter().take(buffer).map(|w| w * value_count).sum();
    let total_width: usize = widths.iter().sum();
    let (offset, bit) = if digital_line {
        (raw_offset / 8, Some((raw_offset % 8) as u8))
    } else {
        (raw_offset, None)
    };
    Ok(RawIndex {
        data_type,
        value_count,
        chunk_bytes: stride * value_count,
        daqmx: Some(Daqmx {
            offset,
            stride,
            buffer_start,
            chunk_bytes: total_width * value_count,
            bit,
        }),
    })
}

/// FNV-1a, used to recognise an already-parsed metadata block.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash = (hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}
