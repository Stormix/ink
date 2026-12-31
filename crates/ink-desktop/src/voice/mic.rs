//! The microphone, as 16 kHz mono sound, and what the level meter shows of it.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, mpsc::channel},
    time::{Duration, Instant},
};

use ink_voice::{Microphone, RATE};
use rune::{
    AudioInputConfig, AudioInputError, AudioInputState, AudioInputStream, Color, LiveShape, Shape,
    privacy::{self, Permission, PermissionStatus},
};

use super::Trouble;

/// Sound that stops arriving for this long means the microphone is gone.
const SILENT: Duration = Duration::from_secs(1);
/// A headset can take a while to switch to its microphone.
const WARM_UP: Duration = Duration::from_secs(3);

const BARS: usize = 50;
pub const METER: [f32; 2] = [BARS as f32 * 4. - 2., 22.];
/// Samples behind each bar.
const STEP: usize = RATE / 20;

pub struct Mic {
    stream: AudioInputStream,
    feed: Microphone,
    tap: Arc<Mutex<Tap>>,
}

struct Tap {
    /// Sound is due before this.
    due: Instant,
    meter: Meter,
}

impl Mic {
    /// Blocks until the user answers macOS and the device has started. Uses the system's microphone
    /// when `device` isn't connected.
    pub fn open(feed: Microphone, meter: Meter, device: Option<String>) -> Result<Self, Trouble> {
        let (answer, allowed) = channel();
        privacy::request(Permission::Microphone, move |status| {
            let _ = answer.send(status);
        });
        // Windows answers when the device is opened.
        if !matches!(
            allowed.recv(),
            Ok(PermissionStatus::Granted | PermissionStatus::Unsupported)
        ) {
            return Err(Trouble::Blocked);
        }
        let tap = Arc::new(Mutex::new(Tap {
            due: Instant::now() + WARM_UP,
            meter,
        }));
        let heard = tap.clone();
        let sound = feed.clone();
        let config = AudioInputConfig::new(RATE as u32, 1)
            .buffer_capacity_samples(RATE)
            .on_samples(move |samples| {
                sound.push(samples);
                let mut tap = heard.lock().unwrap();
                tap.due = Instant::now() + SILENT;
                tap.meter.hear(samples);
            });
        let stream = match device {
            None => open(config),
            // Windows also knows devices that aren't connected, and fails to start them.
            Some(id) => open(config.clone().device_id(id.clone())).or_else(|error| {
                let mut connected = rune::list_audio_input_devices().into_iter();
                match connected.any(|found| found.id() == id) {
                    true => Err(error),
                    false => open(config),
                }
            }),
        };
        let stream = stream.map_err(|error| match error {
            AudioInputError::PermissionDenied(_) => Trouble::Blocked,
            AudioInputError::DeviceNotFound(_) => Trouble::Missing,
            _ => Trouble::Start,
        })?;
        tap.lock().unwrap().due = Instant::now() + WARM_UP;
        Ok(Self { stream, feed, tap })
    }

    /// Ends the recording after the last sound.
    pub fn finish(self) {
        let (stream, feed) = (self.stream.clone(), self.feed.clone());
        std::thread::spawn(move || {
            stream.stop();
            feed.finish();
        });
    }

    pub fn is_lost(&self) -> bool {
        matches!(self.stream.state(), AudioInputState::DeviceLost(_))
            || Instant::now() > self.tap.lock().unwrap().due
    }

    pub fn level(&self) -> f32 {
        self.tap.lock().unwrap().meter.level
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        // Waits for the device, which a broken driver can hold up.
        let stream = self.stream.clone();
        std::thread::spawn(move || stream.stop());
    }
}

fn open(config: AudioInputConfig) -> Result<AudioInputStream, AudioInputError> {
    // Lets a check speak without using a real microphone.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("INK_MICROPHONE_WAV") {
        let bytes = std::fs::read(path).map_err(|_| AudioInputError::Unsupported)?;
        let sound: Vec<f32> = bytes
            .get(44..)
            .ok_or(AudioInputError::Unsupported)?
            .as_chunks()
            .0
            .iter()
            .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.)
            .collect();
        let (stream, feeder) = AudioInputStream::open_synthetic(config)?;
        std::thread::spawn(move || {
            let mut parts = sound.chunks(STEP);
            while feeder.is_active() {
                feeder.push_samples(parts.next().unwrap_or(&[0.; STEP]));
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        return Ok(stream);
    }
    AudioInputStream::open(config)
}

/// Bars for the last few seconds, with T3 Code's timing.
pub struct Meter {
    shape: LiveShape,
    color: Color,
    still: bool,
    level: f32,
    energy: f32,
    count: usize,
    bars: VecDeque<f32>,
}

impl Meter {
    pub fn new(shape: LiveShape, color: Color, still: bool) -> Self {
        let meter = Self {
            shape,
            color,
            still,
            level: 0.,
            energy: 0.,
            count: 0,
            bars: VecDeque::from([0.; BARS]),
        };
        meter.draw();
        meter
    }

    fn hear(&mut self, samples: &[f32]) {
        for sample in samples {
            self.energy += sample * sample;
            self.count += 1;
            if self.count == STEP {
                let target = ((self.energy / STEP as f32).sqrt() * 4.).min(1.);
                let fade = if target > self.level { 0.075 } else { 0.2 };
                let keep = (-(STEP as f32) / RATE as f32 / fade).exp();
                self.level = target + (self.level - target) * keep;
                (self.energy, self.count) = (0., 0);
                self.bars.pop_front();
                self.bars.push_back(self.level);
                self.draw();
            }
        }
    }

    fn draw(&self) {
        let mut shape = Shape::new();
        for (index, level) in self.bars.iter().enumerate() {
            // Quiet speech still moves the bars, and loud speech doesn't fill them.
            let lift = level.powf(0.6);
            let height = if self.still {
                7.
            } else {
                2. + (METER[1] - 3.) * lift
            };
            let bar = [index as f32 * 4., (METER[1] - height) / 2., 2., height];
            shape = shape.rounded_rect(bar, 0., self.color.alpha(0.28 + 0.72 * lift));
        }
        self.shape.set(shape);
    }
}
