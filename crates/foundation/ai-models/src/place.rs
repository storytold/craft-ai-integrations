//! Comparing folders by where they are, not by how their path is written.

use std::path::{Path, PathBuf};

/// Two spellings of one place compare equal: resolved when the folder exists. Case is ignored only
/// where the file system ignores it (Windows, macOS); on Linux `/Models` and `/models` are two
/// different folders.
///
/// shortcut: a volume that tells letters apart on macOS, or such a folder on Windows, counts as one that
/// does not, so of two folders there that differ only in case one is not looked in. Ask the file
/// system once a person has such folders.
pub fn same_place_key(path: &Path) -> String {
    key_of_resolved(&resolved(path))
}

/// Where `path` leads now, through every link. The path as it is written when nothing is there.
pub(crate) fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

/// [`same_place_key`] of a path that is [`resolved`] already. Follows no link again.
pub(crate) fn key_of_resolved(resolved: &Path) -> String {
    let text = resolved.to_string_lossy();
    // Windows resolves a folder that exists to the `\\?\C:\...` form and one that does not to the
    // plain form; drop the prefix so the two spellings still meet.
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let text = text.trim_end_matches(std::path::is_separator);
    if cfg!(any(windows, target_os = "macos")) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two spellings of one place are the same folder only where the file system ignores case,
    /// and a trailing separator never makes a different place.
    #[test]
    fn case_matters_only_where_the_file_system_says_so() {
        let upper = same_place_key(Path::new("/No/Such/Models"));
        let lower = same_place_key(Path::new("/no/such/models/"));
        assert_eq!(upper == lower, cfg!(any(windows, target_os = "macos")));
        assert_eq!(
            same_place_key(Path::new("/no/such/models")),
            lower,
            "a trailing separator never makes a different place"
        );
    }
}
