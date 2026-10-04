use std::fmt;

use crate::bytes::{Cursor, Endian};
use crate::error::{Error, Result};
use crate::format::{swift_double, swift_float};
use crate::timestamp::Timestamp;

/// TDMS raw data type codes (`tdsDataType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataType {
    Void,
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    F32,
    F64,
    Extended,
    F32Unit,
    F64Unit,
    ExtendedUnit,
    String,
    Boolean,
    Timestamp,
    ComplexF32,
    ComplexF64,
    /// Codes the reader does not interpret (fixed point, DAQmx raw, …).
    Other(u32),
}

impl DataType {
    pub fn from_code(code: u32) -> Self {
        match code {
            0x00 => Self::Void,
            0x01 => Self::I8,
            0x02 => Self::I16,
            0x03 => Self::I32,
            0x04 => Self::I64,
            0x05 => Self::U8,
            0x06 => Self::U16,
            0x07 => Self::U32,
            0x08 => Self::U64,
            0x09 => Self::F32,
            0x0A => Self::F64,
            0x0B => Self::Extended,
            0x19 => Self::F32Unit,
            0x1A => Self::F64Unit,
            0x1B => Self::ExtendedUnit,
            0x20 => Self::String,
            0x21 => Self::Boolean,
            0x44 => Self::Timestamp,
            0x0008_000C => Self::ComplexF32,
            0x0010_000D => Self::ComplexF64,
            other => Self::Other(other),
        }
    }

    /// DAQmx scalers use their own type codes.
    pub fn from_daqmx_code(code: u32) -> Self {
        match code {
            0 => Self::U8,
            1 => Self::I8,
            2 => Self::U16,
            3 => Self::I16,
            4 => Self::U32,
            5 => Self::I32,
            6 => Self::U64,
            7 => Self::I64,
            8 => Self::F32,
            9 => Self::F64,
            0xFFFF_FFFF => Self::Timestamp,
            other => Self::Other(other),
        }
    }

    /// Size in bytes of one value, or 0 for variable-length (string) and unknown types.
    pub fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 | Self::Boolean => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 | Self::F32Unit => 4,
            Self::I64 | Self::U64 | Self::F64 | Self::F64Unit | Self::ComplexF32 => 8,
            Self::Extended | Self::ExtendedUnit | Self::Timestamp | Self::ComplexF64 => 16,
            Self::Void | Self::String | Self::Other(_) => 0,
        }
    }

    /// The channel type as the app names it (`float64`, `int32`, `string`, …).
    pub fn display_name(self) -> &'static str {
        match self {
            Self::I8 => "int8",
            Self::I16 => "int16",
            Self::I32 => "int32",
            Self::I64 => "int64",
            Self::U8 => "uint8",
            Self::U16 => "uint16",
            Self::U32 => "uint32",
            Self::U64 => "uint64",
            Self::F32 | Self::F32Unit => "float32",
            Self::F64 | Self::F64Unit | Self::Extended | Self::ExtendedUnit => "float64",
            Self::String => "string",
            Self::Boolean => "boolean",
            Self::Timestamp => "timestamp",
            Self::Void | Self::ComplexF32 | Self::ComplexF64 | Self::Other(_) => "unknown",
        }
    }
}

impl fmt::Display for DataType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// A property value as stored in the file.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Void,
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
    F32(f32),
    F64(f64),
    String(String),
    Boolean(bool),
    Timestamp(Timestamp),
    ComplexF32(f32, f32),
    ComplexF64(f64, f64),
}

impl PropertyValue {
    pub(crate) fn read(cursor: &mut Cursor<'_>, code: u32) -> Result<Self> {
        Ok(match DataType::from_code(code) {
            DataType::Void => Self::Void,
            DataType::I8 => Self::I8(cursor.i8()?),
            DataType::I16 => Self::I16(cursor.i16()?),
            DataType::I32 => Self::I32(cursor.i32()?),
            DataType::I64 => Self::I64(cursor.i64()?),
            DataType::U8 => Self::U8(cursor.u8()?),
            DataType::U16 => Self::U16(cursor.u16()?),
            DataType::U32 => Self::U32(cursor.u32()?),
            DataType::U64 => Self::U64(cursor.u64()?),
            DataType::F32 | DataType::F32Unit => Self::F32(cursor.f32()?),
            DataType::F64 | DataType::F64Unit => Self::F64(cursor.f64()?),
            DataType::Extended | DataType::ExtendedUnit => {
                let endian = cursor.endian;
                Self::F64(extended_to_f64(cursor.take(16)?, endian))
            }
            DataType::String => Self::String(cursor.string()?),
            DataType::Boolean => Self::Boolean(cursor.u8()? != 0),
            DataType::Timestamp => Self::Timestamp(read_timestamp(cursor)?),
            DataType::ComplexF32 => Self::ComplexF32(cursor.f32()?, cursor.f32()?),
            DataType::ComplexF64 => Self::ComplexF64(cursor.f64()?, cursor.f64()?),
            DataType::Other(_) => return Err(Error::CorruptedData),
        })
    }

    /// A plain number, for properties such as `wf_increment` or a scale slope.
    /// Numeric strings count (the file may store `"250"`); booleans and timestamps do not.
    pub fn as_number(&self) -> Option<f64> {
        Some(match *self {
            Self::I8(v) => v as f64,
            Self::I16(v) => v as f64,
            Self::I32(v) => v as f64,
            Self::I64(v) => v as f64,
            Self::U8(v) => v as f64,
            Self::U16(v) => v as f64,
            Self::U32(v) => v as f64,
            Self::U64(v) => v as f64,
            Self::F32(v) => v as f64,
            Self::F64(v) => v,
            Self::String(ref s) => return s.trim().parse().ok(),
            _ => return None,
        })
    }
}

impl fmt::Display for PropertyValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Void => Ok(()),
            Self::I8(v) => write!(f, "{v}"),
            Self::I16(v) => write!(f, "{v}"),
            Self::I32(v) => write!(f, "{v}"),
            Self::I64(v) => write!(f, "{v}"),
            Self::U8(v) => write!(f, "{v}"),
            Self::U16(v) => write!(f, "{v}"),
            Self::U32(v) => write!(f, "{v}"),
            Self::U64(v) => write!(f, "{v}"),
            Self::F32(v) => f.write_str(&swift_float(*v)),
            Self::F64(v) => f.write_str(&swift_double(*v)),
            Self::String(v) => f.write_str(v),
            Self::Boolean(v) => write!(f, "{v}"),
            Self::Timestamp(v) => f.write_str(&v.format()),
            Self::ComplexF32(re, im) => {
                write!(
                    f,
                    "{}{}{}i",
                    swift_float(*re),
                    if *im < 0.0 { "" } else { "+" },
                    swift_float(*im)
                )
            }
            Self::ComplexF64(re, im) => write!(
                f,
                "{}{}{}i",
                swift_double(*re),
                if *im < 0.0 { "" } else { "+" },
                swift_double(*im)
            ),
        }
    }
}

/// Reads a timestamp. Little-endian files store the fraction first.
pub(crate) fn read_timestamp(cursor: &mut Cursor<'_>) -> Result<Timestamp> {
    Ok(match cursor.endian {
        Endian::Little => {
            let fraction = cursor.u64()?;
            Timestamp::new(cursor.i64()?, fraction)
        }
        Endian::Big => {
            let seconds = cursor.i64()?;
            Timestamp::new(seconds, cursor.u64()?)
        }
    })
}

/// Converts a 128-bit IEEE 754 quadruple precision value (LabVIEW's flattened
/// extended format) to the nearest `f64`, truncating the extra mantissa bits.
pub(crate) fn extended_to_f64(bytes: &[u8], endian: Endian) -> f64 {
    let mut b: [u8; 16] = bytes[..16].try_into().unwrap();
    if endian == Endian::Little {
        b.reverse();
    }
    let bits = u128::from_be_bytes(b);
    let sign = (bits >> 127) as u64;
    let exp = ((bits >> 112) & 0x7FFF) as i64;
    let mantissa = (bits >> 60) as u64 & ((1u64 << 52) - 1);
    let (exp64, mant64) = match exp {
        0 => (0, 0),
        0x7FFF => (0x7FF, mantissa),
        e => match e - 16383 + 1023 {
            e if e >= 0x7FF => (0x7FF, 0),
            e if e <= 0 => (0, 0),
            e => (e as u64, mantissa),
        },
    };
    f64::from_bits(sign << 63 | exp64 << 52 | mant64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_conversion() {
        let mut be = [0u8; 16];
        be[0] = 0x3F;
        be[1] = 0xFF;
        assert_eq!(extended_to_f64(&be, Endian::Big), 1.0);
        let mut le = be;
        le.reverse();
        assert_eq!(extended_to_f64(&le, Endian::Little), 1.0);
        let mut be = [0u8; 16];
        be[0] = 0xC0;
        be[2] = 0x40;
        assert_eq!(extended_to_f64(&be, Endian::Big), -2.5);
    }

    #[test]
    fn property_display() {
        assert_eq!(PropertyValue::F64(0.25).to_string(), "0.25");
        assert_eq!(PropertyValue::F64(1.0).to_string(), "1.0");
        assert_eq!(PropertyValue::Boolean(false).to_string(), "false");
        assert_eq!(PropertyValue::String("250".into()).as_number(), Some(250.0));
        assert_eq!(PropertyValue::Boolean(true).as_number(), None);
    }
}

/// Named properties in order of first appearance. A later write of the same name
/// replaces the value in place, as when a later segment updates a property.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Properties {
    entries: Vec<(String, PropertyValue)>,
}

impl Properties {
    pub fn get(&self, name: &str) -> Option<&PropertyValue> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn insert(&mut self, name: String, value: PropertyValue) {
        match self.entries.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 = value,
            None => self.entries.push((name, value)),
        }
    }

    pub fn merge(&mut self, other: Vec<(String, PropertyValue)>) {
        for (name, value) in other {
            self.insert(name, value);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &PropertyValue)> {
        self.entries.iter().map(|(n, v)| (n.as_str(), v))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
