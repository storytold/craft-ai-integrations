#[cfg(target_arch = "wasm32")]
use super::browser;
#[cfg(not(target_arch = "wasm32"))]
use super::EXAMPLE;
use super::SETTINGS_LIMIT;
use serde::de::DeserializeOwned;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use std::{path::PathBuf, sync::OnceLock};
static SETTINGS_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// The desktop supplies its already validated profile directory, including nightly isolation.
pub fn set_config_dir(dir: PathBuf) {
    let _ = SETTINGS_ROOT.set(dir);
}

#[cfg(not(target_arch = "wasm32"))]
fn path() -> Result<PathBuf, String> {
    SETTINGS_ROOT.get().map(|dir| dir.join("wingman.json")).ok_or_else(|| "No desktop settings directory is available.".into())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn open_config() -> Result<(), String> {
    let path = path()?;
    let root = path.parent().ok_or("No settings directory is available.")?;
    fs::create_dir_all(root).map_err(|e| format!("Cannot create settings directory: {e}"))?;
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(&path) {
        Ok(mut file) => {
            if let Err(error) = file.write_all(EXAMPLE.as_bytes()).and_then(|()| file.flush()) {
                drop(file);
                return Err(match fs::remove_file(&path) {
                    Ok(()) => format!("Cannot write wingman.json: {error}"),
                    Err(cleanup) => format!("Cannot write wingman.json: {error}; cannot remove partial template: {cleanup}"),
                });
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("Cannot create wingman.json: {e}")),
    }
    open_editor(&path).map_err(|e| format!("Cannot open {}: {e}", path.display()))
}
#[cfg(windows)]
fn open_editor(path: &Path) -> std::io::Result<()> {
    let root = std::env::var_os("SystemRoot").ok_or_else(|| std::io::Error::other("SystemRoot is missing"))?;
    std::process::Command::new(PathBuf::from(root).join("System32/notepad.exe")).arg(path).spawn().map(|_| ())
}
#[cfg(target_os = "macos")]
fn open_editor(path: &Path) -> std::io::Result<()> {
    let result = std::process::Command::new("/usr/bin/open").arg("-t").arg(path).status()?;
    if result.success() { Ok(()) } else { Err(std::io::Error::other(format!("open exited with {result}"))) }
}
#[cfg(not(any(windows, target_os = "macos", target_arch = "wasm32")))]
fn open_editor(path: &Path) -> std::io::Result<()> {
    open::that_detached(path)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn config<T: DeserializeOwned + Default>() -> Result<T, String> {
    let path = path()?;
    let file = match File::open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        other => other.map_err(|e| format!("Cannot read wingman.json: {e}"))?,
    };
    let mut data = Vec::new();
    file.take(SETTINGS_LIMIT + 1).read_to_end(&mut data).map_err(|e| format!("Cannot read wingman.json: {e}"))?;
    decode_config(&data)
}
#[cfg(target_arch = "wasm32")]
pub(super) fn config<T: DeserializeOwned + Default>() -> Result<T, String> {
    browser::current().map_or_else(|| Ok(T::default()), |s| decode_config(s.as_bytes()))
}
pub(super) fn decode_config<T: DeserializeOwned>(data: &[u8]) -> Result<T, String> {
    if data.len() as u64 > SETTINGS_LIMIT {
        return Err("wingman.json exceeds 1 MiB.".into());
    }
    serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data))
        .map_err(|e| format!("Invalid wingman.json at line {}, column {}.", e.line(), e.column()))
}
