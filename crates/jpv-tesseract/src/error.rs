use std::ffi::NulError;
#[cfg(windows)]
use std::io;
use std::num::TryFromIntError;
#[cfg(windows)]
use std::path::Path;

/// Error raised by tesseract.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
pub(crate) enum Message {
    #[message("String is not null terminated")]
    NulError,
    #[message("Failed integer conversion")]
    TryFromIntError,
    #[message("Failed to create the tesseract API")]
    #[cfg(any(unix, windows))]
    Create,
    #[message(
        "Failed to initialize tesseract for language `{0}`, is its language data installed?"
    )]
    #[cfg(any(unix, windows))]
    Initialize(Box<str>),
    #[message("Bytes per pixel must be a smaller non-zero multiple of width")]
    #[cfg(any(unix, windows))]
    IllegalBytesPerPixel,
    #[message("Image data is smaller than its dimensions")]
    #[cfg(any(unix, windows))]
    ImageTooSmall,
    #[message("Failed to recognize text")]
    #[cfg(any(unix, windows))]
    Recognize,
    #[message("Recognized text is not valid UTF-8")]
    #[cfg(any(unix, windows))]
    InvalidUtf8,
    #[message("Failed to load dynamic library")]
    #[cfg(windows)]
    LoadLibrary,
    #[message("Missing symbol `{0}` in dynamic library")]
    #[cfg(any(unix, windows))]
    MissingSymbol(&'static str),
    #[message("Failed to open registry key")]
    #[cfg(windows)]
    OpenRegistryKey,
    #[message("Failed to get `Path` key from registry")]
    #[cfg(windows)]
    GetRegistryPath,
    #[message("Failed to get `CurrentVersion` key from registry")]
    #[cfg(windows)]
    GetRegistryCurrentVersion,
    #[message("Unsupported version `{0}, expected major version `{1}`")]
    #[cfg(windows)]
    UnsupportedMajorVersion(Box<str>, u32),
    #[message(
        "Not installed, please install it from https://github.com/UB-Mannheim/tesseract/wiki"
    )]
    #[cfg(windows)]
    NotInstalled,
    #[message("Not installed, please install tesseract and its Japanese language data")]
    #[cfg(unix)]
    NotInstalled,
    #[message("Missing language data ({0}), please install it through the installer")]
    #[cfg(windows)]
    MissingLanguage(Box<Path>),
    #[message("Platform is not supported")]
    #[cfg(not(any(unix, windows)))]
    Unsupported,
}

#[derive(Debug, because::Source)]
pub(crate) enum Source {
    Nul(NulError),
    TryFromInt(TryFromIntError),
    #[cfg(any(unix, windows))]
    Library(libloading::Error),
    #[cfg(windows)]
    Io(io::Error),
}
