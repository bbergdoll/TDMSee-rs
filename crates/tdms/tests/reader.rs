mod common;

use std::path::PathBuf;

use common::*;
use tdms::{ChannelModel, Error, FileModel, TdmsReader};

fn testdata(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(name)
}

fn channel<'a>(file: &'a FileModel, group: &str, name: &str) -> &'a ChannelModel {
    file.find_channel(Some(group), name)
        .unwrap_or_else(|| panic!("missing channel {group}/{name}"))
}

fn read_all(reader: &mut TdmsReader, ch: &ChannelModel) -> tdms::ChannelWindow {
    reader
        .read_channel(ch.id, 0, ch.data_count, &mut |_| {})
        .unwrap()
}

// MARK: the generated coverage file (scripts/make_test_tdms.py)

#[test]
fn coverage_file_structure() {
    let reader = TdmsReader::open_complete(testdata("TDMSee Test Coverage.tdms")).unwrap();
    let file = reader.file_model();
    let groups: Vec<&str> = file.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(
        groups,
        [
            "Numeric Types",
            "Waveforms",
            "Channel Lengths",
            "Strings, Booleans & Timestamps",
            "DUT A",
            "DUT B",
            "Operator's Bench Ω",
            "Empty Group",
            "Multi Segment",
            "Interleaved",
            "Big Endian",
        ]
    );
    assert_eq!(file.channel_count(), 43);
    assert!(
        file.groups[7].channels.is_empty(),
        "Empty Group has no channels"
    );

    // File properties are sorted case-insensitively and formatted as text.
    let names: Vec<&str> = file.properties.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "author",
            "Contains Unicode",
            "datetime",
            "description",
            "name",
            "Test Revision"
        ]
    );
    assert_eq!(file.properties[2].value, "2026-09-22 14:30:00.000");
    assert!(file.properties[2].timestamp.is_some());
    assert_eq!(file.properties[1].value, "true");
    assert_eq!(file.properties[1].text(tdms::TimeZone::Local), "true");

    let numeric = &file.groups[0];
    let prop = |name: &str| {
        numeric
            .properties
            .iter()
            .find(|p| p.name == name)
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(prop("prop uint64"), (2u64.pow(63) + 5).to_string());
    assert_eq!(prop("prop float32"), "3.25");
    assert_eq!(prop("prop float64"), "3.141592653589793");
    assert_eq!(prop("prop bool"), "false");

    for (name, length) in [
        ("No Data", 0),
        ("Length 0", 0),
        ("Length 1", 1),
        ("Length 7", 7),
        ("Length 250000", 250_000),
    ] {
        let ch = channel(&file, "Channel Lengths", name);
        assert_eq!(ch.data_count, length, "{name}");
        assert!(!ch.data_count_is_estimated);
    }
    assert_eq!(
        channel(&file, "Channel Lengths", "No Data").type_name(),
        "unknown"
    );
}

#[test]
fn coverage_file_metadata_mapping() {
    let reader = TdmsReader::open_complete(testdata("TDMSee Test Coverage.tdms")).unwrap();
    let file = reader.file_model();
    let sine = channel(&file, "Waveforms", "Sine 1 kHz");
    assert_eq!(sine.unit.as_deref(), Some("V"));
    assert!((sine.sample_rate.unwrap() - 100_000.0).abs() < 1e-6);
    assert_eq!(sine.type_name(), "float64");
    let ramp = channel(&file, "Waveforms", "Noisy Ramp");
    assert_eq!(ramp.sample_rate, Some(250.0));
    assert_eq!(
        ramp.description.as_deref(),
        Some("Uses SampleRate instead of wf_increment")
    );
    assert_eq!(
        channel(&file, "Waveforms", "Thermocouple").unit.as_deref(),
        Some("°C")
    );
    assert_eq!(
        channel(&file, "Numeric Types", "uint8").type_name(),
        "uint8"
    );
    assert_eq!(
        channel(&file, "Strings, Booleans & Timestamps", "Pass/Fail").type_name(),
        "boolean"
    );
}

#[test]
fn coverage_file_values() {
    let mut reader = TdmsReader::open_complete(testdata("TDMSee Test Coverage.tdms")).unwrap();
    let file = reader.file_model();

    let int64 = read_all(&mut reader, channel(&file, "Numeric Types", "int64"));
    assert_eq!(
        &int64.values[..5],
        &[-(2f64.powi(63)), 2f64.powi(63), 0.0, 1.0, -1.0]
    );
    let uint16 = read_all(&mut reader, channel(&file, "Numeric Types", "uint16"));
    assert_eq!(&uint16.values[..4], &[0.0, 65535.0, 0.0, 1.0]);
    let specials = read_all(
        &mut reader,
        channel(&file, "Numeric Types", "float64 Specials"),
    );
    assert!(specials.values[1] == 0.0 && specials.values[1].is_sign_negative());
    assert!(specials.values[2].is_nan());
    assert_eq!(specials.values[3], f64::INFINITY);
    assert_eq!(specials.values[5], 5e-324);

    let labels = read_all(
        &mut reader,
        channel(&file, "Strings, Booleans & Timestamps", "Labels"),
    );
    let strings = labels.strings.unwrap();
    assert_eq!(strings.len(), 20);
    assert_eq!(strings[3], "héllo wörld");
    assert_eq!(strings[4], "日本語テキスト");
    assert_eq!(strings[7], "line\nbreak");
    assert_eq!(strings[2], "");
    assert!(labels.values.iter().all(|v| *v == 0.0));

    let events = read_all(
        &mut reader,
        channel(&file, "Strings, Booleans & Timestamps", "Event Time"),
    );
    let text = |i| events.text(i, tdms::TimeZone::Utc).unwrap();
    assert_eq!(text(0), "2026-09-22 14:30:00.000");
    assert_eq!(text(3), "2026-09-22 14:33:00.750");
    assert_eq!(events.text(20, tdms::TimeZone::Utc), None);
    assert!((events.values[1] - events.values[0] - 60.25).abs() < 1e-6);

    let pass = read_all(
        &mut reader,
        channel(&file, "Strings, Booleans & Timestamps", "Pass/Fail"),
    );
    assert_eq!(&pass.values[..4], &[0.0, 1.0, 1.0, 0.0]);

    // Same-named channels in different groups keep their own data.
    let a = read_all(&mut reader, channel(&file, "DUT A", "VBatt"));
    let b = read_all(&mut reader, channel(&file, "DUT B", "VBatt"));
    assert_eq!((a.values[0], b.values[0]), (12.0, 13.0));
}

#[test]
fn coverage_file_segment_layouts() {
    let mut reader = TdmsReader::open_complete(testdata("TDMSee Test Coverage.tdms")).unwrap();
    let file = reader.file_model();

    // Written across a new object list, a raw-only segment of two chunks, and an
    // incremental segment that shrinks Counter and adds Late Start.
    let chunked = channel(&file, "Multi Segment", "Chunked");
    let counter = channel(&file, "Multi Segment", "Counter");
    let late = channel(&file, "Multi Segment", "Late Start");
    assert_eq!(
        (chunked.data_count, counter.data_count, late.data_count),
        (4000, 3500, 500)
    );
    let counter_values = read_all(&mut reader, counter);
    assert!(counter_values
        .values
        .iter()
        .enumerate()
        .all(|(i, v)| *v == i as f64));
    let chunked_values = read_all(&mut reader, chunked);
    assert!((chunked_values.values[3999] - (3999.0f64 / 50.0).sin()).abs() < 1e-12);
    assert_eq!(read_all(&mut reader, late).values[499], 1499.0);

    let z = read_all(&mut reader, channel(&file, "Interleaved", "Z"));
    assert_eq!(z.values.len(), 2000);
    assert_eq!(z.values[1000], 0.5);
    let y = read_all(&mut reader, channel(&file, "Interleaved", "Y"));
    assert!((y.values[157] - 1.57f64.sin()).abs() < 1e-12);

    let ramp = read_all(&mut reader, channel(&file, "Big Endian", "Ramp int32"));
    assert_eq!((ramp.values[0], ramp.values[499]), (-500.0, 498.0));
    let reciprocal = read_all(
        &mut reader,
        channel(&file, "Big Endian", "Reciprocal float64"),
    );
    assert_eq!(reciprocal.values[3], 250.0);
}

#[test]
fn windows_and_times() {
    let mut reader = TdmsReader::open_complete(testdata("TDMSee Test Coverage.tdms")).unwrap();
    let file = reader.file_model();
    let ch = channel(&file, "Channel Lengths", "Length 250000");
    let window = reader
        .read_channel(ch.id, 249_990, 100, &mut |_| {})
        .unwrap();
    assert_eq!(window.values.len(), 10, "window clipped to the channel");
    assert_eq!(window.values[0], 249_990.0 * 0.5);
    assert!(reader
        .read_channel(ch.id, 300_000, 10, &mut |_| {})
        .unwrap()
        .values
        .is_empty());

    let square = channel(&file, "Waveforms", "Square 5 Hz");
    let window = reader.read_channel(square.id, 100, 3, &mut |_| {}).unwrap();
    let times = window.times.unwrap();
    assert!((times[0] - 0.1).abs() < 1e-12 && (times[2] - 0.102).abs() < 1e-12);
    assert_eq!(window.values, [-1.0, -1.0, -1.0]);

    assert_eq!(
        reader.read_channel(9999, 0, 1, &mut |_| {}),
        Err(Error::ChannelNotFound)
    );
}

#[test]
fn sample_file_opens() {
    let mut reader = TdmsReader::open(testdata("Sample TDMS File.tdms"), &mut |_| {}).unwrap();
    let file = reader.file_model();
    // The Swift reader also listed the file object "/" as a nameless third group,
    // which hid these file properties.
    assert_eq!((file.groups.len(), file.channel_count()), (2, 18));
    assert!(file
        .properties
        .iter()
        .any(|p| p.name == "author" && p.value == "scripts/make_sample_tdms.py"));
    assert!(
        reader.is_complete(),
        "one segment: the head walk finishes on open"
    );
    let first = file.channels().next().unwrap().clone();
    let window = reader
        .read_channel(first.id, 0, 100_000, &mut |_| {})
        .unwrap();
    assert_eq!(window.values.len(), first.data_count.min(100_000));
}

// MARK: synthetic files

#[test]
fn head_index_estimates_then_extends_on_demand() {
    const SEGMENTS: usize = 200;
    const PER: usize = 1000;
    let ch = path("Log", Some("Value"));
    let mut bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW,
        &[
            obj(&path("Log", None), Index::None),
            obj(&ch, raw(F64, PER as u64)),
        ],
        &f64s((0..PER).map(|i| i as f64)),
        None,
    );
    for s in 1..SEGMENTS {
        bytes.extend(segment(
            TOC_RAW,
            &[],
            &f64s((s * PER..(s + 1) * PER).map(|i| i as f64)),
            None,
        ));
    }
    let file_path = temp_file("appended.tdms", &bytes);

    let mut reader = TdmsReader::open_with_budget(&file_path, 50_000, &mut |_| {}).unwrap();
    assert!(!reader.is_complete());
    let model = reader.file_model();
    let value = &model.groups[0].channels[0];
    assert!(value.data_count_is_estimated);
    let total = SEGMENTS * PER;
    assert!(
        value.data_count.abs_diff(total) < total / 50,
        "estimate {} near {total}",
        value.data_count
    );
    assert!(value.count_text().starts_with('~'));

    // A window past the indexed region extends the index first.
    let window = reader
        .read_channel(value.id, total - 500, 500, &mut |_| {})
        .unwrap();
    assert_eq!(window.values.len(), 500);
    assert_eq!(window.values[499], (total - 1) as f64);

    reader.advance_to_end(&mut |_| {}).unwrap();
    let value = reader.file_model().groups[0].channels[0].clone();
    assert_eq!(
        (value.data_count, value.data_count_is_estimated),
        (total, false)
    );
}

#[test]
fn crashed_writer_keeps_whole_values_of_short_chunk() {
    let ch = path("G", Some("C"));
    let mut bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW,
        &[obj(&ch, raw(F64, 4))],
        &f64s([0.0, 1.0, 2.0, 3.0]),
        None,
    );
    // Unknown length, and only 2.5 values of the next chunk reached disk.
    let partial = f64s([4.0, 5.0, 6.0]);
    bytes.extend(segment(TOC_RAW, &[], &partial[..20], Some(u64::MAX)));
    let mut reader = TdmsReader::open_complete(temp_file("crashed.tdms", &bytes)).unwrap();
    let c = reader.file_model().groups[0].channels[0].clone();
    assert_eq!(c.data_count, 6);
    assert_eq!(
        read_all(&mut reader, &c).values,
        [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]
    );
}

#[test]
fn well_formed_segment_with_odd_size_keeps_only_full_chunks() {
    let ch = path("G", Some("C"));
    let mut bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW,
        &[obj(&ch, raw(F64, 2))],
        &f64s([0.0, 1.0]),
        None,
    );
    bytes.extend(segment(TOC_RAW, &[], &f64s([2.0, 3.0, 4.0]), None));
    let reader = TdmsReader::open_complete(temp_file("odd.tdms", &bytes)).unwrap();
    assert_eq!(reader.file_model().groups[0].channels[0].data_count, 4);
}

#[test]
fn channel_without_data_keeps_its_place_in_the_object_list() {
    let (a, b) = (path("G", Some("A")), path("G", Some("B")));
    let mut bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW,
        &[obj(&a, raw(F64, 2)), obj(&b, raw(F64, 2))],
        &f64s([1.0, 2.0, 10.0, 20.0]),
        None,
    );
    // A carries no data here; only B's two values follow.
    bytes.extend(segment(
        TOC_META | TOC_RAW,
        &[obj(&a, Index::None), obj(&b, Index::Same)],
        &f64s([30.0, 40.0]),
        None,
    ));
    // A is back, still ahead of B in chunk order.
    bytes.extend(segment(
        TOC_META | TOC_RAW,
        &[obj(&a, Index::Same)],
        &f64s([3.0, 4.0, 50.0, 60.0]),
        None,
    ));
    let mut reader = TdmsReader::open_complete(temp_file("dropout.tdms", &bytes)).unwrap();
    let file = reader.file_model();
    let a = read_all(&mut reader, channel(&file, "G", "A"));
    let b = read_all(&mut reader, channel(&file, "G", "B"));
    assert_eq!(a.values, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(b.values, [10.0, 20.0, 30.0, 40.0, 50.0, 60.0]);
}

#[test]
fn string_chunks_in_raw_only_segment() {
    let ch = path("G", Some("S"));
    let block = strings(&["a", "bc"]);
    let index = Index::Raw {
        data_type: STR,
        count: 2,
        string_bytes: Some(block.len() as u64),
    };
    let mut bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW,
        &[obj(&ch, index)],
        &block,
        None,
    );
    let mut two = strings(&["de", "f"]);
    two.extend(strings(&["gh", "i"]));
    bytes.extend(segment(TOC_RAW, &[], &two, None));
    let mut reader = TdmsReader::open_complete(temp_file("strings.tdms", &bytes)).unwrap();
    let c = reader.file_model().groups[0].channels[0].clone();
    assert_eq!(
        read_all(&mut reader, &c).strings.unwrap(),
        ["a", "bc", "de", "f", "gh", "i"]
    );
    let tail = reader.read_channel(c.id, 3, 2, &mut |_| {}).unwrap();
    assert_eq!(tail.strings.unwrap(), ["f", "gh"]);
}

fn daqmx_index(offset: u32, count: u64) -> Index {
    let mut b = Vec::new();
    b.extend(0x0000_1269u32.to_le_bytes());
    b.extend(0xFFFF_FFFFu32.to_le_bytes()); // DAQmx raw data type
    b.extend(1u32.to_le_bytes()); // dimension
    b.extend(count.to_le_bytes());
    b.extend(1u32.to_le_bytes()); // one scaler
    b.extend(3u32.to_le_bytes()); // DAQmx int16
    b.extend(0u32.to_le_bytes()); // raw buffer 0
    b.extend(offset.to_le_bytes()); // byte offset within the row
    b.extend(0u32.to_le_bytes()); // sample format bitmap
    b.extend(0u32.to_le_bytes()); // scale id
    b.extend(1u32.to_le_bytes()); // one raw buffer
    b.extend(4u32.to_le_bytes()); // 4 bytes per row
    Index::Bytes(b)
}

#[test]
fn daqmx_scalers_with_linear_scale() {
    let (a, b) = (path("Dev", Some("ai0")), path("Dev", Some("ai1")));
    let mut a_obj = obj(&a, daqmx_index(0, 3));
    a_obj.props = vec![
        ("NI_Scale[1]_Linear_Slope".into(), Prop::F64(2.0)),
        ("NI_Scale[1]_Linear_Y_Intercept".into(), Prop::F64(1.0)),
    ];
    let rows: Vec<u8> = [(1i16, -1i16), (2, -2), (3, -3)]
        .iter()
        .flat_map(|(x, y)| x.to_le_bytes().into_iter().chain(y.to_le_bytes()))
        .collect();
    let bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW | TOC_DAQMX,
        &[a_obj, obj(&b, daqmx_index(2, 3))],
        &[rows.clone(), rows].concat(),
        None,
    );
    let mut reader = TdmsReader::open_complete(temp_file("daqmx.tdms", &bytes)).unwrap();
    let file = reader.file_model();
    let ai0 = channel(&file, "Dev", "ai0");
    assert_eq!((ai0.data_count, ai0.type_name()), (6, "int16"));
    assert_eq!(
        read_all(&mut reader, ai0).values,
        [3.0, 5.0, 7.0, 3.0, 5.0, 7.0]
    );
    assert_eq!(
        read_all(&mut reader, channel(&file, "Dev", "ai1")).values[..3],
        [-1.0, -2.0, -3.0]
    );
}

#[test]
fn rejects_non_tdms_files() {
    let junk = temp_file(
        "junk.tdms",
        b"this is definitely not a TDMS file, just text",
    );
    assert_eq!(
        TdmsReader::open(&junk, &mut |_| {}).err(),
        Some(Error::InvalidFormat)
    );
    let tiny = temp_file("tiny.tdms", b"TDSm");
    assert_eq!(
        TdmsReader::open(&tiny, &mut |_| {}).err(),
        Some(Error::InvalidFormat)
    );
    let missing = TdmsReader::open("/definitely/not/here.tdms", &mut |_| {});
    assert!(matches!(missing, Err(Error::Io(_))));
}

#[test]
fn trailing_garbage_and_broken_tail_keep_earlier_segments() {
    let ch = path("G", Some("C"));
    let mut bytes = segment(
        TOC_META | TOC_NEW_OBJ_LIST | TOC_RAW,
        &[obj(&ch, raw(I32, 3))],
        &i32s([7, 8, 9]),
        None,
    );
    bytes.extend(b"garbage after the last segment, more than 28 bytes long");
    let reader = TdmsReader::open_complete(temp_file("garbage.tdms", &bytes)).unwrap();
    assert_eq!(reader.file_model().groups[0].channels[0].data_count, 3);
}

#[test]
fn channels_carry_their_start() {
    let reader = TdmsReader::open_complete(testdata("TDMSee Test Coverage.tdms")).unwrap();
    let file = reader.file_model();
    let start = |name| {
        let c = channel(&file, "Waveforms", name);
        (c.start_time.map(|t| t.format()), c.start_offset)
    };
    let time = Some("2026-09-22 14:30:00.000".to_owned());
    assert_eq!(start("Sine 1 kHz"), (time.clone(), 0.0));
    assert_eq!(start("Square 5 Hz"), (time, 0.25));
    assert_eq!(start("Thermocouple"), (None, 0.0));
}
