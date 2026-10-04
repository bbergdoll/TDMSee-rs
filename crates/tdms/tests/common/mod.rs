//! A minimal TDMS writer for building test files segment by segment.
#![allow(dead_code)]

pub const TOC_META: u32 = 1 << 1;
pub const TOC_NEW_OBJ_LIST: u32 = 1 << 2;
pub const TOC_RAW: u32 = 1 << 3;
pub const TOC_INTERLEAVED: u32 = 1 << 5;
pub const TOC_BIG_ENDIAN: u32 = 1 << 6;
pub const TOC_DAQMX: u32 = 1 << 7;

pub const NO_RAW_DATA: u32 = 0xFFFF_FFFF;
pub const SAME_AS_PREVIOUS: u32 = 0;

pub const I16: u32 = 2;
pub const I32: u32 = 3;
pub const F64: u32 = 10;
pub const STR: u32 = 0x20;

pub enum Index {
    None,
    Same,
    Raw {
        data_type: u32,
        count: u64,
        string_bytes: Option<u64>,
    },
    Bytes(Vec<u8>),
}

pub enum Prop {
    F64(f64),
    I32(i32),
    Str(String),
}

pub struct Object {
    pub path: String,
    pub index: Index,
    pub props: Vec<(String, Prop)>,
}

pub fn obj(path: &str, index: Index) -> Object {
    Object {
        path: path.into(),
        index,
        props: Vec::new(),
    }
}

pub fn raw(data_type: u32, count: u64) -> Index {
    Index::Raw {
        data_type,
        count,
        string_bytes: None,
    }
}

pub fn path(group: &str, channel: Option<&str>) -> String {
    tdms::path::make(Some(group), channel)
}

fn string(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u32).to_le_bytes());
    out.extend(s.as_bytes());
}

/// A little-endian segment. `next` overrides the next-segment offset, to simulate
/// a writer that crashed (`u64::MAX`) or a length running past EOF.
pub fn segment(toc: u32, objects: &[Object], raw: &[u8], next: Option<u64>) -> Vec<u8> {
    let mut meta = Vec::new();
    if toc & TOC_META != 0 {
        meta.extend((objects.len() as u32).to_le_bytes());
        for o in objects {
            string(&mut meta, &o.path);
            match &o.index {
                Index::None => meta.extend(NO_RAW_DATA.to_le_bytes()),
                Index::Same => meta.extend(SAME_AS_PREVIOUS.to_le_bytes()),
                Index::Raw {
                    data_type,
                    count,
                    string_bytes,
                } => {
                    let len: u32 = if string_bytes.is_some() { 28 } else { 20 };
                    meta.extend(len.to_le_bytes());
                    meta.extend(data_type.to_le_bytes());
                    meta.extend(1u32.to_le_bytes());
                    meta.extend(count.to_le_bytes());
                    if let Some(b) = string_bytes {
                        meta.extend(b.to_le_bytes());
                    }
                }
                Index::Bytes(b) => meta.extend(b),
            }
            meta.extend((o.props.len() as u32).to_le_bytes());
            for (name, value) in &o.props {
                string(&mut meta, name);
                match value {
                    Prop::F64(v) => {
                        meta.extend(F64.to_le_bytes());
                        meta.extend(v.to_le_bytes());
                    }
                    Prop::I32(v) => {
                        meta.extend(I32.to_le_bytes());
                        meta.extend(v.to_le_bytes());
                    }
                    Prop::Str(v) => {
                        meta.extend(STR.to_le_bytes());
                        string(&mut meta, v);
                    }
                }
            }
        }
    }
    let mut out = b"TDSm".to_vec();
    out.extend(toc.to_le_bytes());
    out.extend(4713u32.to_le_bytes());
    out.extend(
        next.unwrap_or((meta.len() + raw.len()) as u64)
            .to_le_bytes(),
    );
    out.extend((meta.len() as u64).to_le_bytes());
    out.extend(meta);
    out.extend(raw);
    out
}

pub fn f64s(values: impl IntoIterator<Item = f64>) -> Vec<u8> {
    values.into_iter().flat_map(f64::to_le_bytes).collect()
}

pub fn i32s(values: impl IntoIterator<Item = i32>) -> Vec<u8> {
    values.into_iter().flat_map(i32::to_le_bytes).collect()
}

/// A string block: u32 end offsets, then the UTF-8 bytes.
pub fn strings(values: &[&str]) -> Vec<u8> {
    let mut ends = Vec::new();
    let mut total = 0u32;
    for v in values {
        total += v.len() as u32;
        ends.extend(total.to_le_bytes());
    }
    ends.extend(values.iter().flat_map(|v| v.bytes()));
    ends
}

/// Writes bytes to a unique temporary file and returns its path.
pub fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("tdmsee-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}
