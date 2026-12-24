use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use craft_ai_core::ErrorKind;

use super::*;

/// A picture drawn in code: color steps, a disc, thin lines and fine texture.
pub(super) fn drawing(width: usize, height: usize) -> Picture {
    let mut bytes = Vec::with_capacity(width * height * 3);
    let (cx, cy) = (width as f32 * 0.45, height as f32 * 0.55);
    let r = width.min(height) as f32 * 0.3;
    for y in 0..height {
        for x in 0..width {
            let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
            let mut p = [230u8, 225, 210];
            if (x / 37 + y / 41) % 3 == 0 {
                p = [(x * 200 / width) as u8, 120, (y * 255 / height) as u8];
            }
            if d < r {
                p = [200, 40, 40];
            }
            if (x + 2 * y) % 53 < 2 || (3 * x + 200 * height - y) % 71 < 3 {
                p = [15, 20, 60];
            }
            if x % 97 > 70 && y % 89 > 60 {
                let t = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)) >> 5;
                p = p.map(|v| v.saturating_sub((t % 60) as u8));
            }
            bytes.extend_from_slice(&p);
        }
    }
    Picture {
        width,
        height,
        channels: 3,
        samples: Samples::Eight(bytes),
    }
}

/// An RGB picture in another layout. Alpha, where asked for, fades from solid at the top left to
/// fully clear at the bottom right. 16-bit values lie between those that 8 bits can hold.
pub(super) fn with_channels(rgb: &Picture, channels: usize, sixteen: bool) -> Picture {
    let bytes = eight(rgb);
    let far = (rgb.width + rgb.height - 2).max(1);
    let mut out = Vec::new();
    for (i, p) in bytes.as_chunks::<3>().0.iter().enumerate() {
        out.extend_from_slice(if channels < 3 { &p[..1] } else { p });
        if channels.is_multiple_of(2) {
            out.push((255 - (i % rgb.width + i / rgb.width) * 255 / far) as u8);
        }
    }
    Picture {
        channels,
        samples: if sixteen {
            Samples::Sixteen(
                out.iter()
                    .map(|v| u16::from(*v) * 255 + u16::from(*v / 2))
                    .collect(),
            )
        } else {
            Samples::Eight(out)
        },
        ..*rgb
    }
}

pub(super) fn eight(picture: &Picture) -> &[u8] {
    match &picture.samples {
        Samples::Eight(v) => v,
        Samples::Sixteen(_) => panic!("an 8-bit picture is expected"),
    }
}

/// A stand-in that answers each source pixel's mean over `reach` pixels around it, 4 × 4 times.
/// It counts its runs and keeps the largest input it was given.
#[derive(Default)]
struct Mean {
    reach: usize,
    runs: AtomicUsize,
    largest: Mutex<usize>,
}

impl Network for std::sync::Arc<Mean> {
    fn run(&self, width: usize, height: usize, planes: Vec<f32>) -> Result<Vec<f32>, AiError> {
        self.runs.fetch_add(1, Ordering::Relaxed);
        let mut largest = self.largest.lock().unwrap();
        *largest = (*largest).max(width * height);
        assert_eq!(((width - 16) % 48, (height - 16) % 48), (0, 0));
        let (w, h) = (width - 2 * BORDER, height - 2 * BORDER);
        let mut out = Vec::with_capacity(48 * w * h);
        for c in 0..3 {
            for y in 0..h * SCALE {
                for x in 0..w * SCALE {
                    let (sx, sy) = (x / SCALE + BORDER, y / SCALE + BORDER);
                    let (mut sum, mut count) = (0.0f64, 0);
                    for ny in sy.saturating_sub(self.reach)..=(sy + self.reach).min(height - 1) {
                        for nx in [
                            sx.saturating_sub(self.reach),
                            sx,
                            (sx + self.reach).min(width - 1),
                        ] {
                            sum += f64::from(planes[(c * height + ny) * width + nx]);
                            count += 1;
                        }
                    }
                    out.push((sum / f64::from(count)) as f32);
                }
            }
        }
        Ok(out)
    }
}

fn mean(reach: usize, tiling: Tiling) -> (std::sync::Arc<Mean>, Enlarger) {
    let network = std::sync::Arc::new(Mean {
        reach,
        ..Mean::default()
    });
    let enlarger = Enlarger {
        network: Box::new(network.clone()),
        tiling,
    };
    (network, enlarger)
}

fn run(enlarger: &Enlarger, picture: &Picture) -> Result<Picture, AiError> {
    enlarger.enlarge(picture, &AtomicBool::new(false), &mut |_| {})
}

/// A model that looks as far as a tile's margin gives the same picture in tiles as in one piece,
/// and is never given more than one tile.
#[test]
fn tiles_give_the_whole_picture_without_growing_with_it() {
    let small = Tiling { side: 2, margin: 1 };
    let picture = drawing(151, 100);
    let (_, whole) = mean(24, Tiling { side: 9, margin: 0 });
    let (network, tiled) = mean(24, small);
    assert_eq!(
        run(&whole, &picture).unwrap(),
        run(&tiled, &picture).unwrap()
    );
    assert!(network.runs.load(Ordering::Relaxed) > 1);
    let side = 2 * 48 + 2 * BORDER;
    assert_eq!(*network.largest.lock().unwrap(), side * side);
}

/// Gray, RGB, alpha, 8 and 16 bits and pictures one pixel wide keep their layout, and each pixel
/// becomes a block of 4 × 4 at its own place.
#[test]
fn every_layout_comes_back_at_its_place() {
    let (_, enlarger) = mean(0, Tiling { side: 2, margin: 1 });
    for (w, h) in [(110, 5), (1, 70), (70, 1), (1, 1)] {
        for channels in 1..=4 {
            for sixteen in [false, true] {
                let picture = with_channels(&drawing(w, h), channels, sixteen);
                let out = run(&enlarger, &picture).unwrap();
                assert_eq!((out.width, out.height), (w * SCALE, h * SCALE));
                assert_eq!(out.channels, channels);
                for i in 0..out.samples.len() {
                    let (x, y) = (i / channels % out.width, i / channels / out.width);
                    let from = ((y / SCALE) * w + x / SCALE) * channels;
                    let c = i % channels;
                    // A fully clear pixel takes its colors from beside it.
                    let clear =
                        channels % 2 == 0 && picture.samples.get(from + channels - 1) == 0.0;
                    if clear && c != channels - 1 {
                        continue;
                    }
                    let (a, b) = (out.samples.get(i), picture.samples.get(from + c));
                    assert!((a - b).abs() < 1e-5, "{w}x{h} {channels} {sixteen} {i}");
                }
            }
        }
    }
}

/// The colors stored under fully clear pixels do not reach the visible ones, and the clear and the
/// solid areas stay fully clear and fully solid.
#[test]
fn colors_under_clear_pixels_do_not_show() {
    let (_, enlarger) = mean(2, Tiling::STANDARD);
    let mut bytes = Vec::new();
    for _ in 0..20 {
        for x in 0..40 {
            bytes.extend_from_slice(if x < 20 {
                &[0, 255, 0, 0]
            } else {
                &[200, 10, 10, 255]
            });
        }
    }
    let picture = Picture {
        width: 40,
        height: 20,
        channels: 4,
        samples: Samples::Eight(bytes),
    };
    let out = run(&enlarger, &picture).unwrap();
    for (i, p) in eight(&out).as_chunks::<4>().0.iter().enumerate() {
        let x = i % out.width / SCALE;
        assert_eq!(p[..3], [200, 10, 10], "at {x}");
        assert!(x >= 19 || p[3] == 0, "at {x}: {}", p[3]);
        assert!(x <= 20 || p[3] == 255, "at {x}: {}", p[3]);
    }
}

/// An alpha edge that lies exactly between two tiles comes out as in one piece: the solid tile
/// beside the clear one does not skip the model.
#[test]
fn an_alpha_edge_between_tiles_looks_as_in_one_piece() {
    let small = Tiling { side: 2, margin: 1 };
    let edge = small.spans(150)[0].keep.end;
    for (width, height) in [(150, 20), (20, 150)] {
        let bytes = (0..width * height).flat_map(|i| {
            let along = if width > height { i % width } else { i / width };
            [90, if along < edge { 255 } else { 0 }]
        });
        let picture = Picture {
            width,
            height,
            channels: 2,
            samples: Samples::Eight(bytes.collect()),
        };
        let (_, whole) = mean(24, Tiling { side: 9, margin: 0 });
        let (_, tiled) = mean(24, small);
        assert_eq!(
            run(&whole, &picture).unwrap(),
            run(&tiled, &picture).unwrap()
        );
    }
}

/// The engine's threads are capped, whatever the computer has: how deep its stacks grow depends on
/// how many there are, and a stack that overflows ends the app.
#[test]
fn the_engine_runs_on_a_few_threads() {
    for (cores, most) in [(1, 1), (4, 4), (96, MAX_THREADS)] {
        let pool = options(cores).unwrap().thread_pool.unwrap();
        assert_eq!(pool.run(rayon::current_num_threads), most);
    }
}

/// A picture with nothing visible comes back clear, with one step told, and the model is not run.
#[test]
fn a_fully_clear_picture_stays_clear() {
    let (network, enlarger) = mean(0, Tiling::STANDARD);
    let picture = Picture {
        width: 3,
        height: 2,
        channels: 2,
        samples: Samples::Eight([90, 0].repeat(6)),
    };
    let mut seen = Vec::new();
    let out = enlarger
        .enlarge(&picture, &AtomicBool::new(false), &mut |s| seen.push(s))
        .unwrap();
    assert_eq!(seen, [Step { done: 0, total: 0 }]);
    assert!(eight(&out).as_chunks::<2>().0.iter().all(|p| p[1] == 0));
    assert_eq!(network.runs.load(Ordering::Relaxed), 0);
}

/// Progress starts at nothing done and moves one tile at a time to the end, over both passes of a
/// transparent picture.
#[test]
fn progress_counts_every_tile() {
    let (_, enlarger) = mean(0, Tiling { side: 2, margin: 1 });
    let mut seen = Vec::new();
    let picture = with_channels(&drawing(200, 30), 4, false);
    enlarger
        .enlarge(&picture, &AtomicBool::new(false), &mut |s| seen.push(s))
        .unwrap();
    let total = seen[0].total;
    assert!(total > 2);
    let done: Vec<usize> = seen.iter().map(|s| s.done).collect();
    assert_eq!(done, (0..=total).collect::<Vec<_>>());
    assert!(seen.iter().all(|s| s.total == total));
}

/// Cancel that comes during a tile takes effect after it, also when it is the last one.
#[test]
fn cancel_stops_between_tiles() {
    for during in 1..=3 {
        let (network, enlarger) = mean(0, Tiling { side: 2, margin: 1 });
        let cancel = AtomicBool::new(false);
        let error = enlarger.enlarge(&drawing(180, 40), &cancel, &mut |s| {
            assert_eq!(s.total, 3);
            if s.done + 1 == during {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(error.unwrap_err().kind, ErrorKind::Cancelled);
        assert_eq!(network.runs.load(Ordering::Relaxed), during);
    }
    let (network, enlarger) = mean(0, Tiling::STANDARD);
    let error = enlarger.enlarge(&drawing(9, 9), &AtomicBool::new(true), &mut |_| {});
    assert_eq!(error.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(network.runs.load(Ordering::Relaxed), 0);
}

/// A size that is too large, empty or not the pixels' own is refused from the numbers alone. An
/// allocation for the first would end the test process.
#[test]
fn a_wrong_size_is_refused_before_anything_is_allocated() {
    let (network, enlarger) = mean(0, Tiling::STANDARD);
    for (width, height) in [
        (usize::MAX / 2, 3),
        (1 << 40, 1 << 40),
        (MAX_SIDE + 1, 1),
        (1025, 1024),
        (0, 5),
        (4, 0),
        (4, 4),
    ] {
        let picture = Picture {
            width,
            height,
            channels: 3,
            samples: Samples::Eight(vec![0; 9]),
        };
        let error = run(&enlarger, &picture).unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidRequest, "{width}x{height}");
    }
    assert!(check_size(1024, 1024).is_ok() && check_size(MAX_SIDE, 256).is_ok());
    assert_eq!(network.runs.load(Ordering::Relaxed), 0);
}

/// A panic in the engine is an error, not the end of the app's worker.
#[test]
fn a_crash_in_the_model_is_an_error() {
    struct Crashes;
    impl Network for Crashes {
        fn run(&self, _: usize, _: usize, _: Vec<f32>) -> Result<Vec<f32>, AiError> {
            panic!("a scripted crash")
        }
    }
    let enlarger = Enlarger {
        network: Box::new(Crashes),
        tiling: Tiling::STANDARD,
    };
    let error = run(&enlarger, &drawing(20, 20)).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Internal);
}

/// An answer of another size, as from a model that enlarges twice, is refused in words.
#[test]
fn an_answer_of_the_wrong_size_is_refused() {
    struct Twice;
    impl Network for Twice {
        fn run(&self, width: usize, height: usize, _: Vec<f32>) -> Result<Vec<f32>, AiError> {
            Ok(vec![0.5; 3 * 4 * (width - 16) * (height - 16)])
        }
    }
    let enlarger = Enlarger {
        network: Box::new(Twice),
        tiling: Tiling::STANDARD,
    };
    let error = run(&enlarger, &drawing(20, 20)).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
}

/// A file that is not a model, or is not there, is an error. One with another checksum is refused
/// before the engine reads it.
#[test]
fn a_file_that_is_not_a_model_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model.onnx");
    let load = |sha256: &str| Enlarger::load(&path, sha256).err().unwrap().kind;
    let checked = digest(b"not a model");
    assert_eq!(load(&checked), ErrorKind::Provider);
    std::fs::write(&path, b"not a model").unwrap();
    assert_eq!(load(&checked), ErrorKind::Provider);
    std::fs::write(&path, b"changed since").unwrap();
    assert_eq!(load(&checked), ErrorKind::Unsupported);
}
