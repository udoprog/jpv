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

/// Open a database using the default method based on current arguments and directories.
pub fn open_from_args(indexes: &[PathBuf], dirs: &Dirs) -> Result<Vec<(Data, Location)>, Error> {
    let found;

    let paths = match indexes {
        [] => {
            found = dirs.indexes().context(Message::FindingIndexes)?;
            &found[..]
        }
        rest => rest,
    };

    let mut output = Vec::new();

    for path in paths {
        let data = r#impl::open(path).with_context(|| Message::Opening(path.clone()))?;
        output.push((data, Location::Path(path.as_path().into())));
    }

    Ok(output)
}
