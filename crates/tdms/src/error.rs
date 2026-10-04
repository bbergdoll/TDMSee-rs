use std::fmt;

/// Errors surfaced by the reader. Mirrors the Swift app's `TDMSReaderError` so the
/// GUI can show the same message and recovery suggestion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    InvalidFormat,
    UnsupportedVersion,
    CorruptedData,
    AllocationFailure,
    Io(String),
    ChannelNotFound,
    Unknown(String),
}

impl Error {
    pub fn recovery_suggestion(&self) -> Option<&'static str> {
        Some(match self {
            Self::Unavailable => "Open a .tdms file, then select a channel.",
            Self::InvalidFormat => {
                "Make sure the selected file has a .tdms extension and was exported correctly."
            }
            Self::UnsupportedVersion => {
                "Re-export the file from a current version of LabVIEW or the TDMS API."
            }
            Self::CorruptedData => "Try re-exporting the file or obtaining a fresh copy.",
            Self::AllocationFailure => "Close other apps to free memory, then try again.",
            Self::Io(_) => "Check file permissions and try again.",
            Self::ChannelNotFound => "Select a different channel or reload the file.",
            Self::Unknown(_) => return None,
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => {
                f.write_str("No TDMS file is open. Open a file before reading channel data.")
            }
            Self::InvalidFormat => f.write_str("Invalid TDMS file format."),
            Self::UnsupportedVersion => f.write_str("Unsupported TDMS file version."),
            Self::CorruptedData => f.write_str("The TDMS file appears to be corrupted."),
            Self::AllocationFailure => {
                f.write_str("Memory allocation failed while reading the file.")
            }
            Self::Io(message) => write!(f, "I/O error: {message}"),
            Self::ChannelNotFound => f.write_str("The requested channel could not be found."),
            Self::Unknown(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
