//! The file of a finished picture.
use crate::account::{
    clock::CancelToken,
    config::is_this_computer,
    error::{Error, ErrorKind},
    http::too_large,
    service::Core,
};
use craft_ai_core::SecretString;
use craft_ai_media::{image_size, sniff::media_type};

/// The only remote host a picture is downloaded from.
const PICTURE_HOST: &str = "https://cdn-2.fakeyou.com/";
/// Longer than any address the server builds.
const MAX_ADDRESS: usize = 4096;
/// The most a file may hold. There is no other way for the app to get a picture that was paid for,
/// so the limits are high.
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PIXELS: u64 = 100_000_000;

/// A downloaded picture. Its first bytes were checked. The pixels were not decoded.
pub(crate) struct PictureFile {
    /// The ending of the file's name.
    pub ending: &'static str,
    pub bytes: Vec<u8>,
}

/// Downloads a picture that was made here.
pub(crate) fn fetch_made(
    core: &Core,
    address: &SecretString,
    cancel: &CancelToken,
) -> Result<PictureFile, Error> {
    if !is_picture_address(address.expose(), core.local) {
        return Err(Error::new(
            ErrorKind::UnknownAddress,
            "ArtCraft gave an address for this picture that is not known, so it was not opened",
        ));
    }
    checked(core.http.picture(address.expose(), MAX_BYTES, cancel)?)
}

/// Text of a person as one line of up to `longest` characters.
pub(crate) fn for_one_line(text: &str, longest: usize) -> String {
    let plain = |c: char| if c.is_control() { ' ' } else { c };
    let line: String = text.chars().map(plain).take(longest).collect();
    line.trim().to_owned()
}

/// Whether a picture may be downloaded from there. With a `local` service only this computer is
/// asked, so a test never reaches the picture host.
fn is_picture_address(address: &str, local: bool) -> bool {
    let plain = address.len() <= MAX_ADDRESS && address.bytes().all(|b| b.is_ascii_graphic());
    let known = if local {
        address
            .strip_prefix("http://")
            .and_then(|rest| rest.split_once('/'))
            .is_some_and(|(host, _)| is_this_computer(host))
    } else {
        address.starts_with(PICTURE_HOST)
    };
    plain && known
}

/// Accepts a picture of a known kind with up to [`MAX_PIXELS`] pixels.
fn checked(bytes: Vec<u8>) -> Result<PictureFile, Error> {
    let known = match media_type(&bytes) {
        Some(("image/png", ending)) => png_size(&bytes).map(|size| (ending, size)),
        Some(("image/gif", ending)) => gif_size(&bytes).map(|size| (ending, size)),
        Some((_, ending)) => image_size(&bytes).map(|size| (ending, size)),
        None => None,
    };
    let known = known.filter(|&(_, (width, height))| width > 0 && height > 0);
    let (ending, (width, height)) = known.ok_or_else(|| {
        Error::new(
            ErrorKind::NotAPicture,
            "the file from ArtCraft is not a picture that can be read",
        )
    })?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(too_large());
    }
    Ok(PictureFile { ending, bytes })
}

/// The width and height of a PNG picture, from its first chunk. Damage after that is not looked for:
/// the person paid for the file, and another program may still open it.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let sides = bytes.get(8..24)?.strip_prefix(b"\0\0\0\rIHDR")?;
    let side = |from: &[u8]| Some(u32::from_be_bytes(from.try_into().ok()?));
    Some((side(sides.get(..4)?)?, side(sides.get(4..)?)?))
}

/// The width and height of a GIF picture, which follow its signature.
fn gif_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let side = |from: &[u8]| Some(u32::from(u16::from_le_bytes(from.try_into().ok()?)));
    Some((side(bytes.get(6..8)?)?, side(bytes.get(8..10)?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_picture_host_is_asked() {
        assert!(is_picture_address(
            "https://cdn-2.fakeyou.com/media/a.png",
            false
        ));
        for other in [
            "http://cdn-2.fakeyou.com/media/a.png",
            "https://cdn-2.fakeyou.com.example/a.png",
            "https://cdn-2.fakeyou.com@example.com/a.png",
            "https://cdn-2.fakeyou.com:444/a.png",
            "https://example.com/https://cdn-2.fakeyou.com/a.png",
            "https://cdn-2.fakeyou.com/a b.png",
            "http://127.0.0.1:80/a.png",
            "",
        ] {
            assert!(!is_picture_address(other, false), "{other}");
        }
    }

    #[test]
    fn a_service_on_this_computer_gives_pictures_of_this_computer_only() {
        assert!(is_picture_address("http://127.0.0.1:80/a.png", true));
        for other in [
            "https://cdn-2.fakeyou.com/a.png",
            "http://192.0.2.1:80/a.png",
            "http://127.0.0.1:80@example.com/a.png",
        ] {
            assert!(!is_picture_address(other, true), "{other}");
        }
    }

    #[test]
    fn the_size_of_every_kind_is_checked() {
        let gif = |sides: &[u8]| [b"GIF89a", sides].concat();
        let png = |sides: &[u8]| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", sides].concat();
        let kind = |bytes| {
            checked(bytes)
                .map(|file| file.ending)
                .map_err(|error| error.kind)
        };
        assert_eq!(kind(png(&[0, 0, 0, 4, 0, 0, 0, 4])), Ok("png"));
        for sides in [[0, 0, 0, 4, 0, 0, 0, 0], [0, 0, 0, 0, 0, 0, 0, 4]] {
            assert_eq!(kind(png(&sides)), Err(ErrorKind::NotAPicture));
        }
        assert_eq!(
            kind(png(&[0, 0, 0, 4, 0, 0, 0])),
            Err(ErrorKind::NotAPicture)
        );
        assert_eq!(kind(png(&[0xFF; 8])), Err(ErrorKind::TooLarge));
        assert_eq!(kind(gif(&[4, 0, 4, 0])), Ok("gif"));
        assert_eq!(kind(gif(&[0, 0, 4, 0])), Err(ErrorKind::NotAPicture));
        assert_eq!(kind(gif(&[4, 0, 4])), Err(ErrorKind::NotAPicture));
        assert_eq!(kind(gif(&[0xFF; 4])), Err(ErrorKind::TooLarge));
        assert_eq!(kind(b"RIFF0000WAVE".to_vec()), Err(ErrorKind::NotAPicture));
    }
}
