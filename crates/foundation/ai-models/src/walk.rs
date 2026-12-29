//! Lists the files of given sizes under a folder. Reads names and sizes only.
//!
//! Limits, so that a person who linked a whole drive does not wait: depth 6 and 200 000 entries. A
//! folder reached twice through a link is read once.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MAX_DEPTH: usize = 6;
const MAX_ENTRIES: usize = 200_000;

/// Every file under `root` with one of `sizes`, and its size. A folder that is not there (an
/// unplugged drive) has none.
pub(crate) fn files_of_size(root: &Path, sizes: &[u64]) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let mut folders = vec![(root.to_owned(), 0)];
    let mut looked_at = 0;
    while let Some((folder, depth)) = folders.pop() {
        if !seen.insert(std::fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone())) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            looked_at += 1;
            if looked_at > MAX_ENTRIES {
                return found;
            }
            let path = entry.path();
            // Not the entry's own metadata: a link counts as what it points to.
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    folders.push((path, depth + 1));
                }
            } else if meta.is_file() && sizes.contains(&meta.len()) {
                found.push((path, meta.len()));
            }
        }
    }
    found.sort();
    found
}
