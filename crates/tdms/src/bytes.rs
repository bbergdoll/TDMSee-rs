//! Bounds-checked, endian-aware cursor. Every metadata field is read through this,
//! so a malformed or truncated file raises `CorruptedData` instead of panicking.

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

pub(crate) struct Cursor<'a> {
    buf: &'a [u8],
    pub pos: usize,
    pub endian: Endian,
}

macro_rules! read_num {
    ($name:ident, $t:ty) => {
        pub fn $name(&mut self) -> Result<$t> {
            const N: usize = std::mem::size_of::<$t>();
            let bytes: [u8; N] = self.take(N)?.try_into().unwrap();
            Ok(match self.endian {
                Endian::Little => <$t>::from_le_bytes(bytes),
                Endian::Big => <$t>::from_be_bytes(bytes),
            })
        }
    };
}

impl<'a> Cursor<'a> {
    /// A cursor over `buf[..limit]` starting at `pos`.
    pub fn new(buf: &'a [u8], limit: usize, pos: usize, endian: Endian) -> Self {
        Self {
            buf: &buf[..limit.min(buf.len())],
            pos,
            endian,
        }
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or(Error::CorruptedData)?;
        let out = self.buf.get(self.pos..end).ok_or(Error::CorruptedData)?;
        self.pos = end;
        Ok(out)
    }

    read_num!(u8, u8);
    read_num!(i8, i8);
    read_num!(u16, u16);
    read_num!(i16, i16);
    read_num!(u32, u32);
    read_num!(i32, i32);
    read_num!(u64, u64);
    read_num!(i64, i64);
    read_num!(f32, f32);
    read_num!(f64, f64);

    /// TDMS strings are a u32 byte count followed by UTF-8 bytes.
    pub fn string(&mut self) -> Result<String> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}

#[inline(always)]
pub(crate) fn load<const N: usize>(buf: &[u8], offset: usize) -> [u8; N] {
    buf[offset..offset + N].try_into().unwrap()
}
