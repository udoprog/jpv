use std::io;
use std::path::PathBuf;

use because::Context;
use terrarium_core::Filesystem;

use super::{open, Data};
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
///
/// The indexes themselves are always opened from the disk, since they are memory
/// mapped. Only the installed ones are looked for in `fs`.
pub fn open_from_args(
    fs: &Filesystem,
    indexes: &[PathBuf],
    dirs: &Dirs,
) -> Result<Vec<(Data, Location)>, Error> {
    let mut output = Vec::new();

    if !indexes.is_empty() {
        for path in indexes {
            let data = open(path).with_context(|| Message::Opening(path.clone()))?;
            output.push((data, Location::Path(path.as_path().into())));
        }

        return Ok(output);
    }

    for path in dirs.indexes(fs).context(Message::FindingIndexes)? {
        match open(&path) {
            Ok(data) => output.push((data, Location::Path(path.into()))),
            Err(error) => {
                log::error!("Failed to open index {}: {error}", path.display());
            }
        }
    }

    Ok(output)
}
