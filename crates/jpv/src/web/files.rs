use std::io;
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};

use because::Context;
use lib::api;
use terrarium::Filesystem;

use super::{Error, Message, Result};

pub(super) async fn list_directory(
    fs: Filesystem,
    request: api::ListDirectory,
) -> Result<api::ListDirectoryResponse> {
    tokio::task::spawn_blocking(move || list(&fs, &request))
        .await
        .context(Message::ListingDirectory)?
}

fn list(fs: &Filesystem, request: &api::ListDirectory) -> Result<api::ListDirectoryResponse> {
    let user = directories::UserDirs::new();
    let home = user.as_ref().map(|user| user.home_dir().to_owned());

    let requested = if request.path.is_empty() {
        home.clone().context(Message::NoHomeDirectory)?
    } else {
        PathBuf::from(&request.path)
    };

    let (dir, file) = locate(fs, &requested, request.nearest)?;

    let mut entries = Vec::new();

    for entry in fs.read_dir(&dir).map_err(|e| io(&dir, e))? {
        let Ok(entry) = entry else {
            continue;
        };

        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };

        let (kind, size) = match fs.metadata(entry.path()) {
            Ok(m) if m.is_dir() => (api::DirectoryEntryKind::Directory, None),
            Ok(m) if m.is_file() => (api::DirectoryEntryKind::File, Some(m.len())),
            _ => (api::DirectoryEntryKind::Other, None),
        };

        entries.push(api::DirectoryEntry { name, kind, size });
    }

    entries.sort_by(|a, b| {
        let a_dir = a.kind == api::DirectoryEntryKind::Directory;
        let b_dir = b.kind == api::DirectoryEntryKind::Directory;
        b_dir
            .cmp(&a_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });

    let mut places = Vec::new();

    let mut place = |kind, path: Option<&Path>| {
        if let Some(path) = path.filter(|p| fs.is_dir(p)).and_then(|p| p.to_str()) {
            places.push(api::Place {
                kind,
                path: path.to_owned(),
            });
        }
    };

    place(api::PlaceKind::Home, home.as_deref());

    if let Some(user) = &user {
        place(api::PlaceKind::Documents, user.document_dir());
        place(api::PlaceKind::Downloads, user.download_dir());
    }

    for root in roots(fs) {
        place(api::PlaceKind::Root, Some(&root));
    }

    Ok(api::ListDirectoryResponse {
        path: utf8(&dir)?,
        parent: dir.parent().map(utf8).transpose()?,
        separator: MAIN_SEPARATOR_STR.to_owned(),
        entries,
        file,
        places,
    })
}

/// The absolute directory to list for `path`, and the name in it `path`
/// named when that is not a directory.
fn locate(fs: &Filesystem, path: &Path, nearest: bool) -> Result<(PathBuf, Option<String>)> {
    let path = std::path::absolute(path).map_err(|e| io(path, e))?;
    let mut current = path.as_path();
    let mut file = None;

    loop {
        match fs.metadata(current) {
            Ok(m) if m.is_dir() => break,
            Ok(_) => {}
            Err(error) if nearest && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io(current, error)),
        }

        if file.is_none() {
            file = current
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned);
        }

        current = current
            .parent()
            .with_context(|| Message::NoSuchDirectory(path.clone()))?;
    }

    let dir = resolve(fs, current).map_err(|e| io(current, e))?;
    Ok((dir, file))
}

/// Resolve links and `..` in an absolute path.
#[cfg(not(windows))]
fn resolve(fs: &Filesystem, path: &Path) -> io::Result<PathBuf> {
    fs.canonicalize(path)
}

/// Canonical paths are verbatim on Windows, such as `\\?\C:\Users`, which isn't
/// how they are written. An absolute path has no `..` there to resolve.
#[cfg(windows)]
fn resolve(_: &Filesystem, path: &Path) -> io::Result<PathBuf> {
    std::path::absolute(path)
}

/// The error with its path, in one message since only the outermost one
/// reaches the UI.
fn io(path: &Path, error: io::Error) -> Error {
    Error::from(Message::PathIo(path.to_owned(), error))
}

fn utf8(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .with_context(|| Message::NotUtf8(path.to_owned()))
}

#[cfg(unix)]
fn roots(_: &Filesystem) -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

#[cfg(windows)]
fn roots(fs: &Filesystem) -> Vec<PathBuf> {
    (b'A'..=b'Z')
        .map(|letter| PathBuf::from(format!("{}:\\", char::from(letter))))
        .filter(|root| fs.is_dir(root))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use lib::api;
    use terrarium::{Filesystem, Memory};

    use super::list;

    /// Written like the absolute paths of the platform, since a path without a
    /// drive is relative on Windows.
    const DIR: &str = if cfg!(windows) { r"C:\dir" } else { "/dir" };

    fn request(path: &Path, nearest: bool) -> api::ListDirectory {
        api::ListDirectory {
            path: path.to_str().unwrap().to_owned(),
            nearest,
        }
    }

    #[test]
    fn lists_directories_first() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        let dir = Path::new(DIR);
        memory.put(dir.join("b.gz"), b"abc").unwrap();
        memory.put(dir.join("A.txt"), b"").unwrap();
        fs.create_dir_all(dir.join("z")).unwrap();
        fs.symlink("z", dir.join("link")).unwrap();
        fs.symlink("missing", dir.join("broken")).unwrap();

        let response = list(&fs, &request(dir, false)).unwrap();

        let entries = response
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.kind, e.size))
            .collect::<Vec<_>>();

        assert_eq!(
            entries,
            [
                ("link", api::DirectoryEntryKind::Directory, None),
                ("z", api::DirectoryEntryKind::Directory, None),
                ("A.txt", api::DirectoryEntryKind::File, Some(0)),
                ("b.gz", api::DirectoryEntryKind::File, Some(3)),
                ("broken", api::DirectoryEntryKind::Other, None),
            ]
        );

        assert_eq!(response.file, None);
        assert!(response.parent.is_some());
    }

    #[test]
    fn file_lists_its_directory() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        let file = Path::new(DIR).join("JMdict_e.gz");
        memory.put(&file, b"").unwrap();

        let response = list(&fs, &request(&file, false)).unwrap();
        assert_eq!(response.path, DIR);
        assert_eq!(response.file.as_deref(), Some("JMdict_e.gz"));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_resolved() {
        let memory = Memory::new();
        let fs = Filesystem::from(memory.clone());
        memory.put("/dir/JMdict_e.gz", b"").unwrap();
        fs.symlink("dir", "/link").unwrap();

        let response = list(&fs, &request(Path::new("/link"), false)).unwrap();
        assert_eq!(response.path, "/dir");
    }

    #[test]
    fn missing_path() {
        let fs = Filesystem::from(Memory::new());
        fs.create_dir_all(DIR).unwrap();
        let missing = Path::new(DIR).join("missing").join("out.gz");

        let error = list(&fs, &request(&missing, false)).unwrap_err();
        assert!(error.to_string().contains("missing"));
        // The OS words this differently per platform.
        let not_found = fs.metadata(&missing).unwrap_err();
        assert_eq!(not_found.kind(), std::io::ErrorKind::NotFound);
        assert!(error.to_string().contains(&not_found.to_string()));

        let response = list(&fs, &request(&missing, true)).unwrap();
        assert_eq!(response.path, DIR);
        assert_eq!(response.file.as_deref(), Some("out.gz"));
    }
}
