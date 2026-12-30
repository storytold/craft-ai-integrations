//! Where the tiles lie. Along one side, tiles start at multiples of [`GRID`], so the model lays its
//! attention windows over the same pixels as it would for the whole picture. Neighboring tiles
//! overlap by two margins, and each keeps its half of the overlap.

use std::ops::Range;

/// The model accepts sides that are its border plus a multiple of this many pixels.
const GRID: usize = 48;

/// One tile along one side, in source pixels without the model's border.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub start: usize,
    /// How much the model is given, past the picture's end when the picture ends sooner.
    pub side: usize,
    /// The pixels of the picture this tile answers for.
    pub keep: Range<usize>,
}

/// The size of a tile and how much of it only gives context.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tiling {
    /// Tile side, in [`GRID`]s.
    pub side: usize,
    /// Context at each inner edge, in halves of a [`GRID`].
    pub margin: usize,
}

impl Tiling {
    pub const STANDARD: Self = Self { side: 7, margin: 3 };

    /// The tiles along a side of `n` pixels. What they keep covers it once, in order.
    pub fn spans(self, n: usize) -> Vec<Span> {
        let side = self.side.max(1) * GRID;
        let margin = (self.margin * GRID / 2).min((side - GRID) / 2);
        let mut spans: Vec<Span> = Vec::new();
        let mut from = 0;
        while from < n {
            let start = from.saturating_sub(margin);
            let last = n - start <= side;
            let to = if last { n } else { start + side - margin };
            spans.push(Span {
                start,
                side: (n - start).min(side).div_ceil(GRID) * GRID,
                keep: from..to,
            });
            from = to;
        }
        spans
    }
}

/// The pixel of a side of `n` pixels at position `i - before`, mirrored at both ends without
/// repeating the edge pixel.
pub(super) fn mirrored(i: usize, before: usize, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let period = 2 * (n - 1);
    let m = (i + before.div_ceil(period) * period - before) % period;
    if m < n { m } else { period - m }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the side, the kept parts cover it once, each lies inside its tile with the whole
    /// margin at an inner edge, and every tile starts on the grid.
    #[test]
    fn the_kept_parts_cover_a_side_once_with_context_around_them() {
        for tiling in [
            Tiling::STANDARD,
            Tiling { side: 3, margin: 2 },
            Tiling { side: 1, margin: 2 },
        ] {
            let margin = (tiling.margin * GRID / 2).min((tiling.side - 1) * GRID / 2);
            for n in 1..1100 {
                let spans = tiling.spans(n);
                let mut next = 0;
                for s in &spans {
                    assert_eq!(s.keep.start, next, "{n}");
                    next = s.keep.end;
                    assert_eq!((s.start % GRID, s.side % GRID), (0, 0), "{n}");
                    assert!(s.side <= tiling.side * GRID && !s.keep.is_empty(), "{n}");
                    let end = s.start + s.side;
                    assert!(s.start == 0 || s.keep.start - s.start >= margin, "{n}");
                    assert!(s.keep.end == n || end - s.keep.end >= margin, "{n}");
                    assert!(s.keep.end <= end, "{n}");
                }
                assert_eq!(next, n);
            }
        }
    }

    /// Mirroring repeats no edge pixel and stays inside a side shorter than the border.
    #[test]
    fn mirroring_stays_inside() {
        let row: Vec<usize> = (0..10).map(|i| mirrored(i, 3, 4)).collect();
        assert_eq!(row, [3, 2, 1, 0, 1, 2, 3, 2, 1, 0]);
        assert!((0..40).all(|i| mirrored(i, 8, 2) < 2 && mirrored(i, 8, 1) == 0));
    }
}
