//! Reader for National Instruments TDMS files, shared by the TDMSee desktop app and
//! command line tool.
//!
//! Reading is split into two passes so that opening a file never touches raw data:
//! an *index pass* that walks segment lead-ins and object lists (only the head of
//! the file at first; the rest on demand or in the background), and *window reads*
//! that resolve `[start, start + count)` arithmetically to the bytes holding it.
//!
//! ```no_run
//! let mut reader = tdms::TdmsReader::open("data.tdms", &mut |_| {})?;
//! let file = reader.file_model();
//! let first = file.channels().next().unwrap();
//! let window = reader.read_channel(first.id, 0, 1000, &mut |_| {})?;
//! println!("{} values", window.values.len());
//! # Ok::<(), tdms::Error>(())
//! ```

mod bytes;
pub mod csv;
mod error;
pub mod filter;
pub mod format;
mod index;
mod model;
pub mod path;
mod reader;
mod timestamp;
mod types;

pub use bytes::Endian;
pub use error::{Error, Result};
pub use model::{
    ChannelId, ChannelModel, ChannelWindow, FileModel, GroupModel, Property, Statistics,
    PALETTE_SIZE,
};
pub use reader::{TdmsReader, BACKGROUND_SLICE, HEAD_BUDGET};
pub use timestamp::{TimeZone, Timestamp};
pub use types::{DataType, Properties, PropertyValue};
