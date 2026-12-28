//! Private files and folders.
use super::{MAX_RECORD, cannot_flush};
use crate::account::generate::record::Record;
use craft_ai_native::owner_only;
use craft_atomic::{AtomicFs, NewFilePermissions, WriteOptions};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

/// The text of a record's file. A record that is too large to be read again is an error.
pub(super) fn text_of(record: &Record) -> io::Result<String> {
    let text = record.to_json();
    let fits = u64::try_from(text.len()).is_ok_and(|len| len <= MAX_RECORD);
    if fits {
        Ok(text)
    } else {
        Err(io::ErrorKind::FileTooLarge.into())
    }
}

pub(super) fn private() -> WriteOptions {
    WriteOptions::default().with_new_file_permissions(NewFilePermissions::Private)
}

/// The whole file, or `None` when it has more than `limit` bytes.
pub(super) fn read_up_to(file: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    File::open(file)?.take(limit + 1).read_to_end(&mut bytes)?;
    Ok((u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= limit).then_some(bytes))
}

/// Creates the folder, and those above it that are not there, for this person alone. Each new one is
/// flushed into the folder that holds it, since a power failure could otherwise take the records too.
pub(super) fn create_private_folder(disk: &dyn AtomicFs, dir: &Path) -> io::Result<()> {
    // A path that is not absolute ends in an empty one.
    let is_named = |dir: &Path| !dir.as_os_str().is_empty();
    let missing: Vec<&Path> = dir
        .ancestors()
        .take_while(|dir| is_named(dir) && !dir.is_dir())
        .collect();
    for dir in missing.into_iter().rev() {
        // The one above it is there by now, so this makes one folder, or finds that of another window.
        owner_only::create_dir_all(dir)?;
        let parent = dir
            .parent()
            .filter(|parent| is_named(parent))
            .unwrap_or(Path::new("."));
        let Err(error) = disk.sync_dir(parent) else {
            continue;
        };
        if !cannot_flush(&error) {
            // The next try creates and flushes it again. A folder with files in it stays.
            let _ = fs::remove_dir(dir);
            return Err(error);
        }
    }
    #[cfg(windows)]
    owner_only::check_private_dir(dir)?;
    Ok(())
}

/// One spelling for each folder, whether it is there yet or not.
pub(super) fn settled(dir: &Path) -> PathBuf {
    let absolute = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    for parent in absolute.ancestors() {
        if let (Ok(real), Ok(rest)) = (parent.canonicalize(), absolute.strip_prefix(parent)) {
            return real.join(rest);
        }
    }
    absolute
}
