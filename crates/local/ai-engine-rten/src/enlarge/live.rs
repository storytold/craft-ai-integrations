//! The real enlarging model. Skipped unless `CRAFT_TEST_ENLARGE_ONNX` names the catalogue's file.
//!
//! `CRAFT_TEST_ENLARGE_SIDES` is a list of picture sides such as `256,512`,
//! `CRAFT_TEST_ENLARGE_PICTURE` a PNG or JPEG to use instead of the drawn one,
//! `CRAFT_TEST_ENLARGE_TILES` a [`Tiling`]'s side and margin (`100,0` takes the picture in one
//! piece), and `CRAFT_TEST_ENLARGE_AT_ONCE` how many enlargements run together. Peak memory is the
//! process's highest so far, so measure one side in one run.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use super::tests::{drawing, eight, with_channels};
use super::tiles::Tiling;
use super::{Enlarger, Picture, SCALE, Samples, digest};

/// Takes a picture of any allowed size in one piece.
const WHOLE: Tiling = Tiling {
    side: 100,
    margin: 0,
};

/// The tiles to use: the ones named, or the standard ones.
fn tiling() -> Tiling {
    let named = std::env::var("CRAFT_TEST_ENLARGE_TILES").unwrap_or_default();
    match named.split_once(',') {
        Some((side, margin)) => Tiling {
            side: side.parse().unwrap(),
            margin: margin.parse().unwrap(),
        },
        None => Tiling::STANDARD,
    }
}

fn model() -> Option<Enlarger> {
    let Some(path) = std::env::var_os("CRAFT_TEST_ENLARGE_ONNX").filter(|v| !v.is_empty()) else {
        eprintln!("skipped: CRAFT_TEST_ENLARGE_ONNX is not set");
        return None;
    };
    let path = PathBuf::from(path);
    let sha256 = digest(&std::fs::read(&path).unwrap());
    Some(Enlarger::load(&path, &sha256).unwrap())
}

/// The pictures to run on: the given one, or a drawing of each side.
fn pictures(sides: &str) -> Vec<Picture> {
    if let Some(path) = std::env::var_os("CRAFT_TEST_ENLARGE_PICTURE").filter(|v| !v.is_empty()) {
        let rgb = crate::picture::decode_picture(&std::fs::read(path).unwrap()).unwrap();
        return vec![Picture {
            width: rgb.width,
            height: rgb.height,
            channels: 3,
            samples: Samples::Eight(rgb.bytes),
        }];
    }
    std::env::var("CRAFT_TEST_ENLARGE_SIDES")
        .unwrap_or_else(|_| sides.to_owned())
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .map(|side| drawing(side, side))
        .collect()
}

fn run(model: &Enlarger, picture: &Picture) -> Picture {
    model
        .enlarge(picture, &AtomicBool::new(false), &mut |_| {})
        .unwrap()
}

/// The process's highest memory use so far, in MiB, where the system says it (Linux).
fn peak_mib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            let line = s.lines().find(|l| l.starts_with("VmHWM:"))?.to_owned();
            line.split_whitespace().nth(1)?.parse::<u64>().ok()
        })
        .unwrap_or(0)
        / 1024
}

/// The largest difference, the sum of differences and how many values there are.
#[derive(Default)]
struct Spread {
    most: u8,
    sum: u64,
    count: u64,
}

impl Spread {
    fn add(&mut self, d: u8) {
        self.most = self.most.max(d);
        self.sum += u64::from(d);
        self.count += 1;
    }

    fn mean(&self) -> f64 {
        self.sum as f64 / self.count.max(1) as f64
    }
}

/// In tiles, the picture comes out as it does in one piece, next to the seams too.
#[test]
#[ignore = "needs the real enlarging model; see the module docs"]
fn tiles_match_the_whole_picture() {
    let Some(mut model) = model() else { return };
    for picture in pictures("512") {
        model.tiling = WHOLE;
        let whole = run(&model, &picture);
        model.tiling = tiling();
        let tiled = run(&model, &picture);
        let seams = |n: usize| -> Vec<usize> {
            let spans = model.tiling.spans(n);
            spans[1..].iter().map(|s| s.keep.start * SCALE).collect()
        };
        let (across, down) = (seams(picture.width), seams(picture.height));
        let near = |seams: &[usize], at: usize| seams.iter().any(|s| s.abs_diff(at) < 16);
        let (mut at_seams, mut elsewhere) = (Spread::default(), Spread::default());
        for (i, (a, b)) in eight(&whole).iter().zip(eight(&tiled)).enumerate() {
            let (x, y) = (i / 3 % whole.width, i / 3 / whole.width);
            let spread = if near(&across, x) || near(&down, y) {
                &mut at_seams
            } else {
                &mut elsewhere
            };
            spread.add(a.abs_diff(*b));
        }
        println!(
            "SEAMS {}x{} {:?}: near seams most {} mean {:.5}, elsewhere most {} mean {:.5}",
            picture.width,
            picture.height,
            model.tiling,
            at_seams.most,
            at_seams.mean(),
            elsewhere.most,
            elsewhere.mean()
        );
        assert!(at_seams.most.max(elsewhere.most) <= 2);
        assert!(at_seams.mean().max(elsewhere.mean()) < 0.002);
    }
}

/// Prints the time and the peak memory of one enlargement, or of several at once. With a small
/// `RUST_MIN_STACK` it also shows how much room the engine's stacks have left.
#[test]
#[ignore = "needs the real enlarging model; see the module docs"]
fn time_and_memory() {
    let Some(mut model) = model() else { return };
    model.tiling = tiling();
    let at_once: usize =
        std::env::var("CRAFT_TEST_ENLARGE_AT_ONCE").map_or(1, |n| n.parse().unwrap());
    for picture in pictures("256") {
        let loaded = peak_mib();
        let started = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..at_once {
                s.spawn(|| run(&model, &picture));
            }
        });
        println!(
            "COST {at_once} of {}x{} {:?} {:.2} s, peak {} MiB ({loaded} MiB with the model loaded)",
            picture.width,
            picture.height,
            model.tiling,
            started.elapsed().as_secs_f64(),
            peak_mib()
        );
    }
}

/// Every layout, thin pictures included, comes back as it was: the same picture, larger.
#[test]
#[ignore = "needs the real enlarging model; see the module docs"]
fn every_layout_keeps_its_look() {
    let Some(model) = model() else { return };
    for (w, h) in [(300, 60), (64, 64), (1, 90), (90, 1), (1, 1)] {
        let rgb = drawing(w, h);
        for channels in 1..=4 {
            for sixteen in [false, true] {
                let picture = with_channels(&rgb, channels, sixteen);
                let out = run(&model, &picture);
                assert_eq!((out.width, out.height), (w * SCALE, h * SCALE));
                let n = w * h * channels;
                let far = (0..n)
                    .map(|i| {
                        let (x, y, c) = (i / channels % w, i / channels / w, i % channels);
                        let mean = (0..SCALE * SCALE)
                            .map(|k| {
                                let (x, y) = (x * SCALE + k % SCALE, y * SCALE + k / SCALE);
                                out.samples.get((y * out.width + x) * channels + c)
                            })
                            .sum::<f32>()
                            / (SCALE * SCALE) as f32;
                        (mean - picture.samples.get(i)).abs()
                    })
                    .sum::<f32>()
                    / n as f32;
                println!("LOOK {w}x{h} channels={channels} sixteen={sixteen} mean {far:.4}");
                assert!(far < 0.02, "{w}x{h} {channels} {sixteen}: {far}");
            }
        }
    }
}
