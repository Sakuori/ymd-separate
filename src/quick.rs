//! The quick way: the MDX-Net model of KUIELab, on the processor. It looks at the song as an
//! image of its frequencies, twelve seconds at a time.

use std::f32::consts::TAU;
use std::path::Path;
use std::sync::Arc;

use rten::{Model, NodeId, RunOptions, ThreadPool};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use crate::audio::{Frame, Mix, Tracks};
use crate::events::{Failure, Kind, Speaker, Told};

/// The image has a row per frequency and a column per moment. These are the ones of the model.
const WINDOW: usize = 6_144;
const HOP: usize = 1_024;
const ROWS: usize = 2_048;
const COLUMNS: usize = 512;
/// Frames in an image.
const PIECE: usize = HOP * (COLUMNS - 1);
/// The edges of a piece come out worse, so they are not used.
const EDGE: usize = WINDOW / 2;
const USED: usize = PIECE - 2 * EDGE;
/// The voice comes out a bit low. Its authors make up for it with this.
const LOUDER: f32 = 1.035;
/// More of them don't make it faster.
const MAX_THREADS: usize = 16;

pub fn separate(
    mix: &mut Mix,
    model: &Path,
    tracks: &mut Tracks,
    speaker: &mut Speaker<impl std::io::Write>,
) -> Result<(), Failure> {
    let quick = Quick::load(model)?;
    speaker.ready(mix.frames())?;
    let mut done = 0;
    while done < mix.frames() {
        let start = done.cast_signed() - EDGE as i64;
        let piece = mix.read(start, PIECE)?;
        let mut voice = quick.voice(&piece)?;
        let left = usize::try_from(mix.frames() - done).unwrap_or(USED);
        let used = EDGE..EDGE + USED.min(left);
        tracks.write(&piece[used.clone()], &voice.drain(used).collect::<Vec<_>>())?;
        done += USED as u64;
        speaker.progress(done)?;
    }
    Ok(())
}

struct Quick {
    model: Model,
    input: NodeId,
    output: NodeId,
    images: Images,
    threads: Arc<ThreadPool>,
}

impl Quick {
    fn load(path: &Path) -> Result<Self, Told> {
        let unknown = || Told::new(Kind::Model, "it is not a model this version knows");
        let model = Model::load_file(path).map_err(|_| unknown())?;
        let (&[input], &[output]) = (model.input_ids(), model.output_ids()) else {
            return Err(unknown());
        };
        // All of them: ymd runs the program so that everything else goes before it.
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let threads = Arc::new(ThreadPool::with_num_threads(threads.min(MAX_THREADS)));
        Ok(Self {
            model,
            input,
            output,
            images: Images::new(),
            threads,
        })
    }

    /// The voice in a piece.
    fn voice(&self, piece: &[Frame]) -> Result<Vec<Frame>, Told> {
        let mut image = Vec::with_capacity(4 * ROWS * COLUMNS);
        for side in 0..2 {
            let wave: Vec<f32> = piece.iter().map(|frame| frame[side]).collect();
            image.extend(self.images.of(&wave));
        }
        let shape = [1, 4, ROWS, COLUMNS];
        let image = NdTensor::from_data(shape, image);
        let options = RunOptions::default().with_thread_pool(Some(Arc::clone(&self.threads)));
        let inputs = vec![(self.input, image.view().into())];
        let run = self.model.run(inputs, &[self.output], Some(options));
        let failed = |e: rten::RunError| Told::new(Kind::Model, e.to_string());
        let voice = run.map_err(failed)?.pop();
        let voice: Option<NdTensor<f32, 4>> = voice.and_then(|voice| voice.try_into().ok());
        let voice = voice
            .filter(|voice| voice.shape() == shape)
            .ok_or_else(|| Told::new(Kind::Model, "the model answers something else"))?
            .into_data();
        let (left, right) = voice.split_at(2 * ROWS * COLUMNS);
        let (left, right) = (self.images.wave(left), self.images.wave(right));
        let both = left.into_iter().zip(right);
        Ok(both.map(|(l, r)| [l * LOUDER, r * LOUDER]).collect())
    }
}

/// Makes images of waves, and waves of images.
struct Images {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// How much of each frame there is after adding up the windows that have it.
    weight: Vec<f32>,
}

impl Images {
    fn new() -> Self {
        let mut planner = FftPlanner::new();
        let angle = |i: usize| TAU * i as f32 / WINDOW as f32;
        let window: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * angle(i).cos()).collect();
        let mut weight = vec![0.0; PIECE + WINDOW];
        for column in 0..COLUMNS {
            for (sum, w) in weight[column * HOP..].iter_mut().zip(&window) {
                *sum += w * w;
            }
        }
        Self {
            forward: planner.plan_fft_forward(WINDOW),
            inverse: planner.plan_fft_inverse(WINDOW),
            window,
            weight,
        }
    }

    /// The image of a piece: its real part, and then its imaginary one.
    fn of(&self, wave: &[f32]) -> Vec<f32> {
        // Outside the piece it goes on as in a mirror.
        let before = wave[1..=EDGE].iter().rev();
        let after = wave[PIECE - EDGE - 1..PIECE - 1].iter().rev();
        let wave: Vec<f32> = before.chain(wave).chain(after).copied().collect();
        let mut image = vec![0.0; 2 * ROWS * COLUMNS];
        let (real, imaginary) = image.split_at_mut(ROWS * COLUMNS);
        let mut buffer = vec![Complex32::ZERO; WINDOW];
        for column in 0..COLUMNS {
            let windowed = wave[column * HOP..].iter().zip(&self.window);
            for (out, (sample, w)) in buffer.iter_mut().zip(windowed) {
                *out = Complex32::new(sample * w, 0.0);
            }
            self.forward.process(&mut buffer);
            for (row, value) in buffer.iter().take(ROWS).enumerate() {
                real[row * COLUMNS + column] = value.re;
                imaginary[row * COLUMNS + column] = value.im;
            }
        }
        image
    }

    fn wave(&self, image: &[f32]) -> Vec<f32> {
        let (real, imaginary) = image.split_at(ROWS * COLUMNS);
        let mut wave = vec![0.0; PIECE + WINDOW];
        let mut buffer = vec![Complex32::ZERO; WINDOW];
        for column in 0..COLUMNS {
            buffer.fill(Complex32::ZERO);
            for row in 0..ROWS {
                let at = row * COLUMNS + column;
                let value = Complex32::new(real[at], imaginary[at]);
                buffer[row] = value;
                if row > 0 {
                    buffer[WINDOW - row] = value.conj();
                }
            }
            self.inverse.process(&mut buffer);
            let windowed = buffer.iter().zip(&self.window);
            for (out, (value, w)) in wave[column * HOP..].iter_mut().zip(windowed) {
                *out += value.re * w;
            }
        }
        let weighted = wave.iter().zip(&self.weight).skip(EDGE).take(PIECE);
        weighted
            .map(|(sample, weight)| sample / (weight * WINDOW as f32))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_gives_back_its_wave() {
        let images = Images::new();
        // With less precision the tone has a noise of its own.
        fn tone(hertz: f64, i: usize) -> f32 {
            (std::f64::consts::TAU * hertz * i as f64 / 44_100.0).sin() as f32
        }
        let heard = |i| 0.4 * tone(82.4, i) + 0.2 * tone(9_000.0, i);
        let worst = |more: fn(usize) -> f32, used: std::ops::Range<usize>| {
            let wave: Vec<f32> = (0..PIECE).map(|i| heard(i) + more(i)).collect();
            let image = images.of(&wave);
            assert_eq!(image.len(), 2 * ROWS * COLUMNS);
            let back = images.wave(&image);
            assert_eq!(back.len(), PIECE);
            used.map(|i| (back[i] - heard(i)).abs()).fold(0.0, f32::max)
        };
        let same = worst(|_| 0.0, EDGE..PIECE - EDGE);
        assert!(same < 1e-3, "{same}");
        // The model doesn't look over 14.7 kHz, so what is there goes away. At the edges, where
        // the tone is cut, some of it stays.
        let high = |i| 0.1 * tone(18_000.0, i);
        let without = worst(high, 2 * EDGE..PIECE - 2 * EDGE);
        assert!(without < 1e-3, "{without}");
    }
}
