//! [`ConsentFile`]: where an app keeps its consent ledger on disk.
//!
//! Consent belongs to the app (it says exactly what that app sends), so each app has its own file,
//! `consent/<app>.json` under the AI directory. The ledger type and its rules live in
//! `craft_ai_core::ConsentLedger`; this adds the file handling.
//!
//! **Fails closed.** A missing file is an empty ledger (nothing agreed yet). A damaged one is an
//! error from [`load`](ConsentFile::load), and [`load_or_empty`](ConsentFile::load_or_empty) treats
//! it as empty, so damage can only make the app ask again, never skip asking.

use std::path::{Path, PathBuf};

use craft_ai_core::{AiError, AppId, ConsentLedger, ErrorKind};

use crate::{fsutil, paths};

/// Largest consent file accepted, in bytes.
const MAX_BYTES: usize = 256 * 1024;

/// One app's consent ledger on disk.
#[derive(Clone, Debug)]
pub struct ConsentFile {
    path: PathBuf,
}

impl ConsentFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The standard file for `app`, or `None` if there is no config directory.
    pub fn at_default_location(app: &AppId) -> Option<Self> {
        paths::ai_dir().map(|d| Self::new(d.join("consent").join(file_name(app))))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the ledger. A missing file is an empty ledger; a damaged one is an error.
    pub fn load(&self) -> Result<ConsentLedger, AiError> {
        let bytes = fsutil::read_capped(&self.path, MAX_BYTES)
            .map_err(|_| problem("the consent file could not be read"))?;
        match bytes {
            None => Ok(ConsentLedger::default()),
            Some(b) => {
                serde_json::from_slice(&b).map_err(|_| problem("the consent file is damaged"))
            }
        }
    }

    /// Reads the ledger, treating any problem as "nothing agreed yet".
    pub fn load_or_empty(&self) -> ConsentLedger {
        self.load().unwrap_or_default()
    }

    pub fn save(&self, ledger: &ConsentLedger) -> Result<(), AiError> {
        let json = encoded(ledger).map_err(|_| problem("could not encode the consent file"))?;
        fsutil::with_lock(&self.path, || fsutil::atomic_write(&self.path, &json))
            .map_err(|_| problem("the consent file could not be written"))
    }

    /// Reads the ledger, changes it and writes it, and lets no other caller of this method in
    /// between. Use it instead of [`load`](Self::load) and [`save`](Self::save) when another window
    /// can change the file too: an agreement that was taken back there does not come back.
    ///
    /// A damaged file counts as empty. One that cannot be read is an error, and stays as it is.
    pub fn change(
        &self,
        change: impl FnOnce(&mut ConsentLedger),
    ) -> Result<ConsentLedger, AiError> {
        let written = fsutil::with_lock(&self.path, || {
            let bytes = fsutil::read_capped(&self.path, MAX_BYTES).or_else(|error| {
                let damaged = error.kind() == std::io::ErrorKind::InvalidData;
                if damaged { Ok(None) } else { Err(error) }
            })?;
            let mut ledger: ConsentLedger = bytes
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            change(&mut ledger);
            fsutil::atomic_write(&self.path, &encoded(&ledger)?)?;
            Ok(ledger)
        });
        written.map_err(|_| problem("the consent file could not be written"))
    }
}

/// The bytes of the file. A ledger that would be too large to read again is an error.
fn encoded(ledger: &ConsentLedger) -> std::io::Result<Vec<u8>> {
    let json = serde_json::to_vec_pretty(ledger)?;
    if json.len() > MAX_BYTES {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    Ok(json)
}

fn problem(what: &str) -> AiError {
    AiError::new(ErrorKind::Internal, what)
}

/// A file name that is safe whatever the app id holds (ids may contain `/`, `.` and `:`), and
/// unique per id: the readable part is cleaned, and a hash of the exact id is appended.
fn file_name(app: &AppId) -> String {
    let clean: String = app
        .as_str()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    let mut hash: u32 = 0x811c_9dc5;
    for b in app.as_str().bytes() {
        hash = (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    format!("{clean}-{hash:08x}.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_ai_core::consent::ConsentRecord;
    use craft_ai_core::{CapabilityId, ConnectionId};

    fn app(s: &str) -> AppId {
        AppId::new(s).unwrap()
    }

    fn ledger_with_record() -> ConsentLedger {
        let mut l = ConsentLedger::default();
        l.records.push(ConsentRecord {
            app: app("photocraft"),
            connection: ConnectionId::new("c1").unwrap(),
            destination: "https://api.example.com".into(),
            capability: Some(CapabilityId::parse("image.inpaint").unwrap()),
            kinds: vec![],
            expires_at: Some(1_000),
            unknown_steps: vec![],
            tool_results: false,
        });
        l
    }

    #[test]
    fn missing_is_empty_and_save_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let f = ConsentFile::new(dir.path().join("consent").join("a.json"));
        assert_eq!(f.load().unwrap(), ConsentLedger::default());
        f.save(&ledger_with_record()).unwrap();
        assert_eq!(f.load().unwrap(), ledger_with_record());
    }

    /// Every change is made to what the one before it wrote.
    #[test]
    fn changes_beside_each_other_lose_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let f = ConsentFile::new(dir.path().join("consent").join("a.json"));
        let changes: Vec<_> = (0..8)
            .map(|_| {
                let f = f.clone();
                std::thread::spawn(move || {
                    f.change(|ledger| ledger.records.extend(ledger_with_record().records))
                        .map(drop)
                })
            })
            .collect();
        for change in changes {
            change.join().unwrap().unwrap();
        }
        assert_eq!(f.load().unwrap().records.len(), 8);

        for damaged in [b"{ broken".to_vec(), vec![b' '; MAX_BYTES + 1]] {
            std::fs::write(f.path(), damaged).unwrap();
            assert!(f.change(|_| {}).unwrap().records.is_empty());
            assert_eq!(f.load().unwrap(), ConsentLedger::default());
        }
        std::fs::remove_file(f.path()).unwrap();
        std::fs::create_dir(f.path()).unwrap();
        assert!(f.change(|_| {}).is_err());
    }

    /// A file that the next read would refuse is not written, so the agreements in it stay.
    #[test]
    fn a_ledger_that_is_too_large_leaves_the_file_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let f = ConsentFile::new(dir.path().join("a.json"));
        let kept = ledger_with_record();
        f.save(&kept).unwrap();
        let mut large = ConsentLedger::default();
        for _ in 0..MAX_BYTES / 64 {
            large.records.extend(ledger_with_record().records);
        }
        assert!(f.change(|ledger| *ledger = large.clone()).is_err());
        assert!(f.save(&large).is_err());
        assert_eq!(f.load().unwrap(), kept);
    }

    #[test]
    fn damage_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let f = ConsentFile::new(dir.path().join("a.json"));
        std::fs::write(f.path(), "{ broken").unwrap();
        assert!(f.load().is_err());
        assert!(f.load_or_empty().records.is_empty());
        std::fs::write(f.path(), vec![b' '; MAX_BYTES + 1]).unwrap();
        assert!(f.load().is_err());
    }

    #[test]
    fn file_names_are_safe_and_distinct() {
        let a = file_name(&app("../../etc/passwd"));
        assert!(!a.contains('/') && !a.contains('\\') && !a.contains(".."));
        assert!(a.ends_with(".json"));
        // Ids that clean to the same text still get different names.
        assert_ne!(file_name(&app("a/b")), file_name(&app("a.b")));
        assert_eq!(file_name(&app("a/b")), file_name(&app("a/b")));
        let long = file_name(&app(&"x".repeat(120)));
        assert!(long.len() < 60);
    }

    #[test]
    fn default_location_is_per_app() {
        // Only checks the shape; the directory itself depends on the machine.
        if let Some(f) = ConsentFile::at_default_location(&app("photocraft")) {
            assert!(f.path().to_string_lossy().contains("consent"));
        }
    }
}
