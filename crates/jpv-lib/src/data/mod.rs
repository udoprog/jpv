//! Open index files, memory mapped where supported.

pub(crate) use self::r#impl::Data;

#[cfg(feature = "memmap")]
#[path = "mmap.rs"]
mod r#impl;

#[cfg(not(feature = "memmap"))]
#[path = "buf.rs"]
mod r#impl;

pub use self::r#impl::open;

#[cfg(any(unix, windows))]
mod installed;

#[cfg(any(unix, windows))]
pub use self::installed::{open_from_args, Error};
