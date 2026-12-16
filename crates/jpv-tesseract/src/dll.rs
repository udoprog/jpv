use std::ffi::CString;
use std::io;
use std::path::PathBuf;

use because::Context;
use libloading::os::windows::LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR;

use crate::error::Error;
use crate::error::Message::*;
use crate::Result;

pub use crate::dynamic::{Tesseract, TesseractString};

/// Open the tesseract library.
pub fn open(language: &str) -> Result<Tesseract> {
    let key = match winctx::OpenRegistryKey::local_machine().open("Software\\Tesseract-OCR") {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(Error::from(NotInstalled)),
        Err(e) => return Err(e).context(OpenRegistryKey),
    };

    let path = PathBuf::from(key.get_string("Path").context(GetRegistryPath)?);

    let version = key
        .get_string("CurrentVersion")
        .context(GetRegistryCurrentVersion)?;

    let version = version.to_string_lossy();

    let Some((major @ "5", _)) = version.split_once('.') else {
        return Err(Error::from(UnsupportedMajorVersion(
            version.as_ref().into(),
            5,
        )));
    };

    let dll = path.join(format!("libtesseract-{major}.dll"));
    let tessdata = path.join("tessdata");

    let expected_data = tessdata.join(format!("{}.traineddata", language));

    if !expected_data.is_file() {
        return Err(Error::from(MissingLanguage(expected_data.into())));
    }

    let tessdata = tessdata.into_os_string();
    let tessdata = tessdata.to_string_lossy();

    let language = CString::new(language).context(NulError)?;
    let tessdata = CString::new(tessdata.as_ref()).context(NulError)?;

    unsafe {
        let lib = libloading::os::windows::Library::load_with_flags(
            dll,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        )
        .context(LoadLibrary)?;

        crate::dynamic::open(lib.into(), path.into(), Some(&tessdata), &language)
    }
}
