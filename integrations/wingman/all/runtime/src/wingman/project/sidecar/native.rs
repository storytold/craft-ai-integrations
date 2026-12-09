use super::super::{merge, wire};
use super::LIMIT;
use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

fn filename(project: &Path) -> Result<PathBuf, String> {
    let mut name = project.file_name().ok_or("The project has no filename.")?.to_os_string();
    name.push("-wingman.json");
    Ok(project.with_file_name(name))
}

fn regular(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(format!("{} is not a regular session file.", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub(super) fn read(project: &Path) -> Result<Option<Value>, String> {
    let path = filename(project)?;
    if !regular(&path)? {
        return Ok(None);
    }
    let file = File::open(&path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > LIMIT {
        return Err("The adjacent Wingman session exceeds 16 MiB.".into());
    }
    super::decode(&bytes).map(Some)
}

fn create(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.write(true).read(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn lock(path: &Path) -> Result<File, String> {
    let mut name = path.as_os_str().to_os_string();
    name.push(".lock");
    let path = PathBuf::from(name);
    let file = if regular(&path)? { OpenOptions::new().read(true).write(true).open(&path).map_err(|e| e.to_string())? } else { create(&path)? };
    file.try_lock().map_err(|_| "Another window is saving this Wingman session. Retry saving chats.".to_owned())?;
    Ok(file)
}

fn write(path: &Path, value: &Value) -> Result<(), String> {
    wire::check_size(value)?;
    let bytes = super::export(value)?;
    let temporary = path.with_file_name(format!(".wingman-{}.json", merge::new_id()));
    let mut file = create(&temporary)?;
    let result = (|| {
        file.write_all(bytes.as_bytes()).and_then(|()| file.sync_all()).map_err(|e| e.to_string())?;
        drop(file);
        fs::rename(&temporary, path).map_err(|e| format!("Cannot replace the Wingman session: {e}"))?;
        #[cfg(unix)]
        {
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            File::open(parent).and_then(|dir| dir.sync_all()).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub(super) fn store(project: &Path, expected: &Value, value: &Value, persisted: bool) -> Result<(), String> {
    let path = filename(project)?;
    let _lock = lock(&path)?;
    // A missing file is a new project or Save As destination; never compare it to an
    // unrelated document. An existing session is replaced only at the reviewed version.
    match read(project)? {
        Some(current) if &current != expected => {
            return Err("The adjacent Wingman session changed in another window. Retry saving chats to merge it.".into());
        }
        Some(current) if &current == value => return Ok(()),
        None if persisted => return Err("The adjacent Wingman session was removed; it has not been recreated.".into()),
        _ => {}
    }
    write(&path, value)
}

pub(super) fn clear(project: &Path) -> Result<(), String> {
    let path = filename(project)?;
    if regular(&path)? {
        let _lock = lock(&path)?;
        write(&path, &Value::Null)?;
    }
    Ok(())
}

pub(super) fn erase(project: &Path, value: &Value) -> Result<(), String> {
    let path = filename(project)?;
    regular(&path)?;
    let _lock = lock(&path)?;
    write(&path, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecars_do_not_touch_projects_and_reject_stale_or_malformed_replacements() {
        let root = std::env::temp_dir().join(format!("wingman-sidecar-{}", merge::new_id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("scene.fcproj");
        fs::write(&path, b"native project").unwrap();
        let mut pane = crate::Wingman::<()>::default();
        pane.restore_project(&{
            let mut pane = crate::Wingman::<()>::default();
            pane.composer.text = "private draft".into();
            pane.project_snapshot().unwrap()
        })
        .unwrap();
        let value = pane.project_snapshot().unwrap();
        store(&path, &Value::Null, &value, false).unwrap();
        assert_eq!(read(&path).unwrap(), Some(value.clone()));
        assert_eq!(fs::read(&path).unwrap(), b"native project");
        assert!(store(&path, &Value::Null, &Value::Null, true).is_err());
        clear(&path).unwrap();
        assert_eq!(read(&path).unwrap(), Some(Value::Null));
        fs::write(filename(&path).unwrap(), b"{ invalid").unwrap();
        assert!(store(&path, &value, &Value::Null, true).is_err());
        assert_eq!(fs::read(filename(&path).unwrap()).unwrap(), b"{ invalid");
        fs::remove_file(filename(&path).unwrap()).unwrap();
        assert!(store(&path, &value, &Value::Null, true).is_err());
        assert!(!filename(&path).unwrap().exists());
        fs::remove_dir_all(root).unwrap();
    }
}
