//! Enlarges a small picture 4 times on this computer: pixels in, pixels out, no job and no
//! connection.
//!
//! The model is one file, the waifu2x `swin_unet` art model with noise level 2, named with its size
//! and SHA-256 in the catalogue (`craft_ai_features::enlarge_picture`). It takes a `[1, 3, h, w]`
//! RGB picture in 0..1, takes 8 pixels away on each side, and answers [`SCALE`] times
//! larger.
//!
//! - **Memory** does not grow with the picture beyond the picture itself: the model runs on
//!   overlapping tiles (see `tiles`), and only the middle of each answer is kept.
//! - **Transparency** is enlarged on its own. Clear pixels take the colors around them first, so
//!   what is stored under them does not show at the edge (see `clear`).
//! - **The layout stays**: gray, RGB, with or without alpha, 8 or 16 bits, comes back the same.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use craft_ai_core::{AiError, ErrorKind};
use rten::{Model, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use sha2::{Digest, Sha256};

use crate::sam21::read_bounded;

mod clear;
mod tiles;

use tiles::{Span, Tiling, mirrored};

/// How many times larger each side of the answer is.
pub const SCALE: usize = 4;
/// The most pixels taken. The answer has 16 times as many.
pub const MAX_PIXELS: usize = 1024 * 1024;
/// The longest side taken, for a long, thin picture.
pub const MAX_SIDE: usize = 4096;

/// Source pixels the model takes away on each side.
const BORDER: usize = 8;
/// The largest model file read; the catalogue's file is 19 MB.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// The most threads the model runs on. The engine's stacks grow with their number, and with 96 they
/// have overflowed. More than 8 are hardly faster.
const MAX_THREADS: usize = 8;

/// A picture as pixels, row by row, without padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// 1 gray, 2 gray and alpha, 3 RGB, 4 RGB and alpha. Alpha is not multiplied into the colors.
    pub channels: usize,
    pub samples: Samples,
}

/// The values of a [`Picture`], `width × height × channels` of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Samples {
    Eight(Vec<u8>),
    Sixteen(Vec<u16>),
}

impl Samples {
    fn len(&self) -> usize {
        match self {
            Self::Eight(v) => v.len(),
            Self::Sixteen(v) => v.len(),
        }
    }

    /// `len` zeros of the same depth.
    fn blank(&self, len: usize) -> Self {
        match self {
            Self::Eight(_) => Self::Eight(vec![0; len]),
            Self::Sixteen(_) => Self::Sixteen(vec![0; len]),
        }
    }

    /// The value at `i` as 0..1.
    fn get(&self, i: usize) -> f32 {
        match self {
            Self::Eight(v) => v.get(i).map_or(0.0, |v| f32::from(*v) / 255.0),
            Self::Sixteen(v) => v.get(i).map_or(0.0, |v| f32::from(*v) / 65535.0),
        }
    }

    /// Stores 0..1 at `i`, rounded to the depth. A value that is not a number is stored as 0.
    fn set(&mut self, i: usize, value: f32) {
        let value = value.clamp(0.0, 1.0);
        match self {
            Self::Eight(v) => {
                if let Some(v) = v.get_mut(i) {
                    *v = (value * 255.0).round() as u8;
                }
            }
            Self::Sixteen(v) => {
                if let Some(v) = v.get_mut(i) {
                    *v = (value * 65535.0).round() as u16;
                }
            }
        }
    }
}

/// How far an enlargement is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub done: usize,
    pub total: usize,
}

/// Whether a picture of this size can be enlarged. Reads the numbers only, so an app can ask before
/// it decodes the picture.
pub fn check_size(width: usize, height: usize) -> Result<(), AiError> {
    if width == 0 || height == 0 {
        return Err(AiError::invalid("The picture is empty."));
    }
    if width.max(height) > MAX_SIDE || width.saturating_mul(height) > MAX_PIXELS {
        return Err(AiError::invalid(format!(
            "The picture is too large to enlarge here (over {MAX_PIXELS} pixels, or a side over {MAX_SIDE})."
        )));
    }
    Ok(())
}

/// The model, or a stand-in for it in a test.
trait Network: Send + Sync {
    /// Runs on `width` × `height` RGB planes in 0..1. The answer is RGB planes of the picture
    /// without its border, [`SCALE`] times larger.
    fn run(&self, width: usize, height: usize, planes: Vec<f32>) -> Result<Vec<f32>, AiError>;
}

/// The enlarging model in memory. Loading is the slow part, so keep it between pictures. Several
/// callers may use one at the same time: they share its threads, and each needs its own memory.
pub struct Enlarger {
    network: Box<dyn Network>,
    tiling: Tiling,
}

impl Enlarger {
    /// Reads the model file, which `FolderDesk::ready_native` in `craft-ai-client` finds or
    /// downloads. `sha256` is the checksum the catalogue names for it, in hex. The bytes the model
    /// is made from are checked here, so a file that changed after an earlier check is refused.
    pub fn load(weights: &Path, sha256: &str) -> Result<Self, AiError> {
        let bytes = read_bounded(weights, MAX_FILE_BYTES).map_err(|e| match e {
            Some(e) => failed("could not be read", e),
            None => not_this_model(),
        })?;
        if !digest(&bytes).eq_ignore_ascii_case(sha256) {
            return Err(not_this_model());
        }
        let network = guarded(|| {
            // Loading does a little work on rten's shared threads, which are not capped.
            let model = Model::load(bytes).map_err(|e| failed("could not be loaded", e))?;
            // As many as rten would use: one for each fast physical core.
            let options = options(rten::thread_pool().run(rayon::current_num_threads))?;
            Ok(Rten { model, options })
        })?;
        Ok(Self {
            network: Box::new(network),
            tiling: Tiling::STANDARD,
        })
    }

    /// The picture [`SCALE`] times larger, with the same channels and depth.
    ///
    /// `cancel` is read before each tile, so Cancel takes effect after the tile that is running.
    /// `progress` is called on this thread, first with nothing done and then after each tile. A
    /// picture with nothing visible has no tiles, so its only step is 0 of 0.
    pub fn enlarge(
        &self,
        picture: &Picture,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(Step),
    ) -> Result<Picture, AiError> {
        let Picture {
            width,
            height,
            channels,
            ref samples,
        } = *picture;
        check_size(width, height)?;
        if !(1..=4).contains(&channels) || samples.len() != width * height * channels {
            return Err(AiError::invalid(
                "The picture's pixels do not match its size.",
            ));
        }
        let has_alpha = channels % 2 == 0;
        let colors = if has_alpha { channels - 1 } else { channels };
        let alpha = has_alpha.then(|| clear::alpha(picture));
        let visible = alpha.as_ref().is_none_or(|a| a.iter().any(|v| *v > 0.0));
        let mut out = Picture {
            width: width * SCALE,
            height: height * SCALE,
            channels,
            samples: samples.blank(samples.len() * SCALE * SCALE),
        };
        let (columns, rows) = (self.tiling.spans(width), self.tiling.spans(height));
        let passes = match (visible, has_alpha) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        };
        let mut pace = Pace {
            cancel,
            progress,
            step: Step {
                done: 0,
                total: columns.len() * rows.len() * passes,
            },
        };
        pace.start()?;
        if !visible {
            return Ok(out);
        }

        let color = clear::colors(picture, colors, alpha.as_deref());
        for (y, x) in pairs(&rows, &columns) {
            let tile = self.tile(&color, colors, (width, height), (x, y))?;
            tile.keep(x, y, |to, rgb| {
                for c in 0..colors {
                    let v = if colors == 1 {
                        rgb.iter().sum::<f32>() / 3.0
                    } else {
                        rgb.get(c).copied().unwrap_or(0.0)
                    };
                    out.samples.set((to.1 * out.width + to.0) * channels + c, v);
                }
            });
            pace.advance()?;
        }
        drop(color);
        if let Some(alpha) = alpha {
            for (y, x) in pairs(&rows, &columns) {
                let tile = if clear::is_flat(&alpha, width, x, y) {
                    None
                } else {
                    Some(self.tile(&alpha, 1, (width, height), (x, y))?)
                };
                let mut store = |to: (usize, usize), v: f32| {
                    let (low, high) =
                        clear::around(&alpha, width, height, (to.0 / SCALE, to.1 / SCALE));
                    let i = (to.1 * out.width + to.0) * channels + colors;
                    out.samples.set(i, v.clamp(low, high));
                };
                match tile {
                    Some(tile) => {
                        tile.keep(x, y, |to, rgb| store(to, rgb.iter().sum::<f32>() / 3.0));
                    }
                    None => {
                        for ty in y.keep.start * SCALE..y.keep.end * SCALE {
                            for tx in x.keep.start * SCALE..x.keep.end * SCALE {
                                store((tx, ty), 0.0);
                            }
                        }
                    }
                }
                pace.advance()?;
            }
        }
        Ok(out)
    }

    /// The model's answer for one tile of `source`, which has `channels` values a pixel.
    fn tile(
        &self,
        source: &[f32],
        channels: usize,
        (width, height): (usize, usize),
        (x, y): (&Span, &Span),
    ) -> Result<Answer, AiError> {
        let (w, h) = (x.side + 2 * BORDER, y.side + 2 * BORDER);
        let mut planes = Vec::with_capacity(3 * w * h);
        for c in 0..3 {
            for ty in 0..h {
                let row = mirrored(y.start + ty, BORDER, height) * width;
                for tx in 0..w {
                    let i = (row + mirrored(x.start + tx, BORDER, width)) * channels;
                    let c = if channels == 1 { 0 } else { c };
                    planes.push(source.get(i + c).copied().unwrap_or(0.0));
                }
            }
        }
        let values = guarded(|| self.network.run(w, h, planes))?;
        let (width, height) = (x.side * SCALE, y.side * SCALE);
        if values.len() != 3 * width * height {
            return Err(not_this_model());
        }
        Ok(Answer {
            width,
            height,
            values,
        })
    }
}

/// The model's answer for one tile, as RGB planes.
struct Answer {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

impl Answer {
    /// Hands over the part of the tile that is kept: each pixel's place in the enlarged picture
    /// and its RGB.
    fn keep(&self, x: &Span, y: &Span, mut store: impl FnMut((usize, usize), [f32; 3])) {
        let plane = self.width * self.height;
        for ty in y.keep.start * SCALE..y.keep.end * SCALE {
            for tx in x.keep.start * SCALE..x.keep.end * SCALE {
                let i = (ty - y.start * SCALE) * self.width + tx - x.start * SCALE;
                let rgb = [0, 1, 2].map(|c| self.values.get(c * plane + i).copied().unwrap_or(0.0));
                store((tx, ty), rgb);
            }
        }
    }
}

/// The SHA-256 of `bytes` in lower-case hex.
fn digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Every row with every column.
fn pairs<'a>(rows: &'a [Span], columns: &'a [Span]) -> impl Iterator<Item = (&'a Span, &'a Span)> {
    rows.iter()
        .flat_map(move |y| columns.iter().map(move |x| (y, x)))
}

/// Cancel and progress, asked and told between tiles.
struct Pace<'a> {
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(Step),
    step: Step,
}

impl Pace<'_> {
    fn start(&mut self) -> Result<(), AiError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(AiError::cancelled());
        }
        (self.progress)(self.step);
        Ok(())
    }

    fn advance(&mut self) -> Result<(), AiError> {
        self.step.done += 1;
        self.start()
    }
}

/// The real model on rten. It runs on the processor, on threads of its own.
struct Rten {
    model: Model,
    options: RunOptions,
}

/// Runs on `cores` threads, at most [`MAX_THREADS`].
fn options(cores: usize) -> Result<RunOptions, AiError> {
    let threads = cores.clamp(1, MAX_THREADS);
    let pool = ThreadPool::with_num_threads(threads);
    // A pool whose threads could not start would run the model on every core instead.
    if pool.run(rayon::current_num_threads) != threads {
        return Err(failed("could not be loaded", "no threads for it"));
    }
    Ok(RunOptions::default().with_thread_pool(Some(Arc::new(pool))))
}

impl Network for Rten {
    fn run(&self, width: usize, height: usize, planes: Vec<f32>) -> Result<Vec<f32>, AiError> {
        let x = NdTensor::from_data([1, 3, height, width], planes);
        let out = self
            .model
            .run_one(x.view().into(), Some(self.options.clone()))
            .map_err(|e| failed("failed", e))?;
        let t: NdTensor<f32, 4> = out.try_into().map_err(|_| not_this_model())?;
        let expected = [
            1,
            3,
            (height - 2 * BORDER) * SCALE,
            (width - 2 * BORDER) * SCALE,
        ];
        if t.shape() != expected {
            return Err(not_this_model());
        }
        Ok(t.to_vec())
    }
}

/// Runs `f`, turning a panic in the engine into an error. A stack overflow is not a panic: it ends
/// the app, which is why [`MAX_THREADS`] exists.
fn guarded<T>(f: impl FnOnce() -> Result<T, AiError>) -> Result<T, AiError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(AiError::new(
            ErrorKind::Internal,
            "The enlarging model stopped unexpectedly.",
        ))
    })
}

fn failed(what: &str, e: impl std::fmt::Display) -> AiError {
    AiError::new(
        ErrorKind::Provider,
        format!("The enlarging model {what}: {e}"),
    )
}

fn not_this_model() -> AiError {
    AiError::unsupported("This file is not the enlarging model Craft AI expects.")
}

#[cfg(test)]
mod live;
#[cfg(test)]
mod tests;
