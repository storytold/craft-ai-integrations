//! Transparency: the alpha plane, and colors for the pixels that are fully clear.

use super::Picture;
use super::tiles::Span;

/// The alpha of every pixel, 0..1. It is the last channel.
pub(super) fn alpha(picture: &Picture) -> Vec<f32> {
    let n = picture.channels;
    (0..picture.width * picture.height)
        .map(|i| picture.samples.get(i * n + n - 1))
        .collect()
}

/// The first `colors` channels of every pixel, 0..1. A fully clear pixel takes the mean of the
/// neighbors that have a color, outward from the visible ones, one ring at a time.
pub(super) fn colors(picture: &Picture, colors: usize, alpha: Option<&[f32]>) -> Vec<f32> {
    let (w, h, n) = (picture.width, picture.height, picture.channels);
    let mut out = Vec::with_capacity(w * h * colors);
    for i in 0..w * h {
        out.extend((0..colors).map(|c| picture.samples.get(i * n + c)));
    }
    let Some(alpha) = alpha else {
        return out;
    };
    let mut known: Vec<bool> = alpha.iter().map(|a| *a > 0.0).collect();
    let mut queued = known.clone();
    let mut ring: Vec<usize> = (0..w * h).filter(|i| known[*i]).collect();
    while !ring.is_empty() {
        let mut next = Vec::new();
        for i in ring {
            for j in neighbors(i, w, h) {
                if !queued[j] {
                    queued[j] = true;
                    next.push(j);
                }
            }
        }
        // The whole ring reads the ring before it, so the result does not depend on the order.
        let filled: Vec<[f32; 3]> = next
            .iter()
            .map(|i| {
                let mut sum = [0.0; 3];
                let mut count = 0.0;
                for j in neighbors(*i, w, h).filter(|j| known[*j]) {
                    for (c, s) in sum.iter_mut().take(colors).enumerate() {
                        *s += out[j * colors + c];
                    }
                    count += 1.0;
                }
                sum.map(|s| s / count)
            })
            .collect();
        for (i, color) in next.iter().zip(filled) {
            out[i * colors..(i + 1) * colors].copy_from_slice(&color[..colors]);
            known[*i] = true;
        }
        ring = next;
    }
    out
}

/// The up to eight pixels around pixel `i`.
fn neighbors(i: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % w, i / w);
    (y.saturating_sub(1)..=(y + 1).min(h - 1))
        .flat_map(move |ny| (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |nx| ny * w + nx))
        .filter(move |j| *j != i)
}

/// The least and the most alpha of the source pixel at `(x, y)` and those around it. The enlarged
/// alpha stays between them, so clear areas stay fully clear and solid ones fully solid.
pub(super) fn around(alpha: &[f32], w: usize, h: usize, (x, y): (usize, usize)) -> (f32, f32) {
    let mut range = (f32::MAX, f32::MIN);
    for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
        for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
            let a = alpha[ny * w + nx];
            range = (range.0.min(a), range.1.max(a));
        }
    }
    range
}

/// Whether the pixels a tile answers for, and one more around them, all have the same alpha. The
/// model is then not needed for them.
pub(super) fn is_flat(alpha: &[f32], w: usize, x: &Span, y: &Span) -> bool {
    let h = alpha.len() / w;
    let first = alpha[y.keep.start * w + x.keep.start];
    (y.keep.start.saturating_sub(1)..(y.keep.end + 1).min(h)).all(|ny| {
        (x.keep.start.saturating_sub(1)..(x.keep.end + 1).min(w))
            .all(|nx| alpha[ny * w + nx] == first)
    })
}
