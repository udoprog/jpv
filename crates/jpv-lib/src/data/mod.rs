//! Open index files, memory mapped where supported.

pub(crate) use self::r#impl::Data;

#[cfg(feature = "memmap")]
#[path = "mmap.rs"]
mod r#impl;

#[cfg(not(feature = "memmap"))]
#[path = "buf.rs"]
mod r#impl;

pub use self::r#impl::open;

use std::io;
use std::path::PathBuf;

use because::Context;

use crate::database::Location;
use crate::dirs::Dirs;

/// Error raised while opening database files.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
enum Message {
    #[message("Finding indexes")]
    FindingIndexes,
    #[message("Opening {0}")]
    Opening(PathBuf),
}

#[derive(Debug, because::Source)]
enum Source {
    Dirs(crate::dirs::Error),
    Io(io::Error),
}

/// Open the given `indexes`, or the installed ones if there are none.
///
/// An installed index which can't be opened is logged and skipped, while one
/// in `indexes` is an error.
pub fn open_from_args(indexes: &[PathBuf], dirs: &Dirs) -> Result<Vec<(Data, Location)>, Error> {
    let mut output = Vec::new();

    if !indexes.is_empty() {
        for path in indexes {
            let data = open(path).with_context(|| Message::Opening(path.clone()))?;
            output.push((data, Location::Path(path.as_path().into())));
        }

        return Ok(output);
    }

    for path in dirs.indexes().context(Message::FindingIndexes)? {
        match open(&path) {
            Ok(data) => output.push((data, Location::Path(path.into()))),
            Err(error) => {
                log::error!("Failed to open index {}: {error}", path.display());
            }
        }
    }

    Ok(output)
}
