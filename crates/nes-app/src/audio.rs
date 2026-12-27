//! Plays sound on the default output device.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// How much sound to keep waiting, in seconds. Less means less delay but more risk of gaps.
const TARGET: f64 = 0.06;
/// If more than this is waiting, the oldest is dropped.
const LIMIT: f64 = 0.25;
/// Largest change of the sample rate, too small to hear.
const MAX_CORRECTION: f64 = 0.005;

#[derive(Default)]
struct Queue {
    samples: VecDeque<f32>,
    /// Playing, rather than waiting for the queue to fill.
    playing: bool,
    last: f32,
}

impl Queue {
    fn next(&mut self, target: usize) -> f32 {
        if !self.playing && self.samples.len() >= target {
            self.playing = true;
        }
        match self.samples.pop_front() {
            Some(sample) if self.playing => self.last = sample,
            Some(sample) => {
                self.samples.push_front(sample);
                self.last *= 0.99;
            }
            // Fade out instead of jumping to silence, which would click.
            None => {
                self.playing = false;
                self.last *= 0.99;
            }
        }
        self.last
    }
}

pub struct Audio {
    queue: Arc<Mutex<Queue>>,
    sample_rate: f64,
    /// Average number of samples waiting.
    waiting: f64,
    // Sound stops when this is dropped.
    _stream: Stream,
}

impl Audio {
    pub fn new() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let sample_rate = config.sample_rate().0 as f64;
        let queue = Arc::new(Mutex::new(Queue::default()));
        let format = config.sample_format();
        let config = config.into();
        let stream = match format {
            SampleFormat::F32 => start::<f32>(&device, &config, queue.clone()),
            SampleFormat::I32 => start::<i32>(&device, &config, queue.clone()),
            SampleFormat::I16 => start::<i16>(&device, &config, queue.clone()),
            other => Err(format!("unsupported sample format {other}")),
        }?;
        Ok(Audio {
            queue,
            sample_rate,
            waiting: TARGET * sample_rate,
            _stream: stream,
        })
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// Queues samples. Returns the rate to make the next ones at: the emulator is timed by the
    /// computer's clock and the sound by the sound card's, and those always differ a little.
    pub fn play(&mut self, samples: &[f32]) -> f64 {
        let target = TARGET * self.sample_rate;
        let mut queue = self.queue.lock().unwrap();
        queue.samples.extend(samples);
        let waiting = queue.samples.len();
        if waiting as f64 > LIMIT * self.sample_rate {
            queue.samples.drain(..waiting - target as usize);
        }
        drop(queue);
        self.waiting += (waiting as f64 - self.waiting) * 0.05;
        let error = (target - self.waiting) / target;
        self.sample_rate * (1.0 + (error * 0.01).clamp(-MAX_CORRECTION, MAX_CORRECTION))
    }
}

fn start<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    queue: Arc<Mutex<Queue>>,
) -> Result<Stream, String> {
    let channels = config.channels as usize;
    let target = (TARGET * config.sample_rate.0 as f64) as usize;
    let stream = device
        .build_output_stream(
            config,
            move |output: &mut [T], _| {
                let mut queue = queue.lock().unwrap();
                for frame in output.chunks_mut(channels) {
                    frame.fill(T::from_sample(queue.next(target)));
                }
            },
            |e| eprintln!("Sound: {e}"),
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_until_the_queue_is_full_enough() {
        let mut queue = Queue::default();
        queue.samples.extend([0.5, 0.6]);
        assert_eq!(queue.next(3), 0.0);
        queue.samples.push_back(0.7);
        assert_eq!([(); 3].map(|_| queue.next(3)), [0.5, 0.6, 0.7]);
        assert!((queue.next(3) - 0.7 * 0.99).abs() < 1e-6);
        assert!(!queue.playing);
    }
}
