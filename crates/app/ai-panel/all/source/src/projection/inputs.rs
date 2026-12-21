#[cfg(windows)]
use std::fs;
use std::{io, path::Path};

#[cfg(unix)]
pub(super) type Stamp = [u8; 0];
#[cfg(windows)]
pub(super) type Stamp = [u8; 32];

#[cfg(unix)]
pub(super) fn stamp(_: &Path) -> io::Result<Stamp> {
    Ok([])
}
#[cfg(unix)]
pub(super) fn publish(source: &Path, dest: &Path, _: &Stamp) -> io::Result<()> {
    std::os::unix::fs::symlink(source, dest)
}

#[cfg(windows)]
fn copy_digest(source: &Path, mut dest: impl io::Write) -> io::Result<Stamp> {
    use io::Read;
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(source)?;
    let mut hash = Sha256::new();
    let mut buf = [0; 16 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hash.finalize().into());
        }
        hash.update(&buf[..n]);
        dest.write_all(&buf[..n])?;
    }
}

#[cfg(windows)]
pub(super) fn stamp(source: &Path) -> io::Result<Stamp> {
    copy_digest(source, io::sink())
}
#[cfg(windows)]
pub(super) fn publish(source: &Path, dest: &Path, expected: &Stamp) -> io::Result<()> {
    // A hard link would mutate an already published tree on the next in-place save.
    if copy_digest(source, fs::File::create(dest)?)? != *expected {
        return Err(io::Error::other(format!("{} changed during projection; rebuild to retry", source.display())));
    }
    Ok(())
}
