//! Lists the files of given sizes under a folder. Reads names and sizes only.
//!
//! Limits, so that a person who linked a whole drive does not wait: depth 6 and 200 000 entries. A
//! folder reached twice through a link is read once, where it is nearest to the top.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use craft_ai_core::AiError;

const MAX_DEPTH: usize = 6;
const MAX_ENTRIES: usize = 200_000;

/// Every file under `root` with one of `sizes`, and its size. A folder that is not there (an
/// unplugged drive) has none. `go_on` is asked at every entry, and its error ends the listing: one
/// folder on a slow network drive can hold many.
pub(crate) fn files_of_size(
    root: &Path,
    sizes: &[u64],
    go_on: &dyn Fn() -> Result<(), AiError>,
) -> Result<Vec<(PathBuf, u64)>, AiError> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    // First in, first out: the shortest way to a folder comes first, so the depth limit cuts off the least.
    let mut folders = VecDeque::from([(root.to_owned(), 0)]);
    let mut looked_at = 0;
    while let Some((folder, depth)) = folders.pop_front() {
        if !seen.insert(std::fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone())) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            go_on()?;
            looked_at += 1;
            if looked_at > MAX_ENTRIES {
                return Ok(found);
            }
            let path = entry.path();
            // Not the entry's own metadata: a link counts as what it points to.
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    folders.push_back((path, depth + 1));
                }
            } else if meta.is_file() && sizes.contains(&meta.len()) {
                found.push((path, meta.len()));
            }
        }
    }
    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A cancel ends the listing where it is, not after all the folders were read.
    #[test]
    fn a_cancel_ends_the_listing_at_once() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c", "d"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let asked = Cell::new(0);
        let answer = files_of_size(dir.path(), &[1], &|| {
            asked.set(asked.get() + 1);
            if asked.get() == 2 {
                return Err(AiError::cancelled());
            }
            Ok(())
        });
        assert!(answer.is_err());
        assert_eq!(asked.get(), 2, "nothing is listed after the cancel");
        assert_eq!(
            files_of_size(dir.path(), &[1], &|| Ok(())).unwrap().len(),
            4
        );
    }
}
