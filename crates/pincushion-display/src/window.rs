//! Optional desktop playback for projects that render into a framebuffer.

use super::Frame;
use embedded_graphics::pixelcolor::Gray2;
use minifb::{Key, KeyRepeat, Scale, Window, WindowOptions};
use std::time::{Duration, Instant};

pub use minifb::Key as ProjectKey;

/// Input for one project update. Keys contain newly pressed keys, including playback keys.
pub struct Controls {
    pub advance: bool,
    pub paused: bool,
    pub grayscale: bool,
    pub keys: Vec<ProjectKey>,
}

struct Playback {
    paused: bool,
    grayscale: bool,
    interval: Duration,
    last_step: Duration,
}

impl Playback {
    fn controls(&mut self, now: Duration, keys: Vec<ProjectKey>) -> Controls {
        if keys.contains(&Key::Space) {
            self.paused = !self.paused;
            self.last_step = now;
        }
        self.grayscale ^= keys.contains(&Key::G);
        let advance = if self.paused {
            keys.contains(&Key::Right)
        } else {
            now.saturating_sub(self.last_step) >= self.interval
        };
        if advance {
            self.last_step = now;
        }
        Controls {
            advance,
            paused: self.paused,
            grayscale: self.grayscale,
            keys,
        }
    }
}

/// Runs on the desktop main thread.
///
/// The callback draws the selected framebuffer and returns title status on the
/// initial frame, playback steps or key presses. Both frames must retain their
/// original, matching dimensions. Title and status must not contain NUL.
/// The interval must be positive. Slow frames do not trigger catch-up steps.
/// Space pauses, Right steps while paused, G switches palette and Escape closes.
pub fn run(
    title: &str,
    mono: &mut Frame,
    gray: &mut Frame<Gray2>,
    grayscale: bool,
    interval: Duration,
    mut update: impl FnMut(Controls, &mut Frame, &mut Frame<Gray2>) -> Result<String, String>,
) -> Result<(), String> {
    let size = mono.size;
    let width = size.width as usize;
    let height = size.height as usize;
    if size != gray.size {
        return Err("both palettes must use the same display size".into());
    }
    if title.contains('\0') {
        return Err("window title must not contain NUL".into());
    }
    if interval.is_zero() {
        return Err("playback interval must be positive".into());
    }
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(mono.pixels.len())
        .map_err(|error| error.to_string())?;
    pixels.resize(mono.pixels.len(), 0);
    let mut window = Window::new(
        title,
        width,
        height,
        WindowOptions {
            scale: Scale::X2,
            ..WindowOptions::default()
        },
    )
    .map_err(|error| error.to_string())?;
    window.set_target_fps(30);
    let started = Instant::now();
    let mut playback = Playback {
        paused: false,
        grayscale,
        interval,
        last_step: Duration::ZERO,
    };
    let mut first_frame = true;
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let controls = playback.controls(started.elapsed(), window.get_keys_pressed(KeyRepeat::No));
        if first_frame || controls.advance || !controls.keys.is_empty() {
            let grayscale = controls.grayscale;
            let status = update(controls, mono, gray)?;
            if mono.size != size || gray.size != size {
                return Err("frame dimensions changed during playback".into());
            }
            if status.contains('\0') {
                return Err("window status must not contain NUL".into());
            }
            window.set_title(&format!("{title} | {status}"));
            let source = if grayscale {
                &gray.pixels
            } else {
                &mono.pixels
            };
            for (pixel, &shade) in pixels.iter_mut().zip(source) {
                *pixel = u32::from(shade) * 0x0001_0101;
            }
            first_frame = false;
        }
        window
            .update_with_buffer(&pixels, width, height)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_window_configuration_is_rejected_before_opening() -> Result<(), String> {
        use embedded_graphics::geometry::Size;

        let frame = &mut Frame::new(Size::new(2, 2)).map_err(|error| error.to_string())?;
        let gray = &mut Frame::four_levels(Size::new(2, 3)).map_err(|error| error.to_string())?;
        let update = |_: Controls, _: &mut Frame, _: &mut Frame<Gray2>| Ok(String::new());
        let interval = Duration::from_millis(150);
        assert!(run("Test", frame, gray, false, interval, update).is_err());

        let gray = &mut Frame::four_levels(Size::new(2, 2)).map_err(|error| error.to_string())?;
        assert!(run("Test", frame, gray, false, Duration::ZERO, update).is_err());
        assert!(run("Test\0", frame, gray, false, interval, update).is_err());
        Ok(())
    }

    #[test]
    fn playback_pauses_steps_and_resumes_without_catch_up() {
        let ms = Duration::from_millis;
        let mut playback = Playback {
            paused: false,
            grayscale: false,
            interval: ms(150),
            last_step: Duration::ZERO,
        };
        let mut controls = |time, keys| playback.controls(ms(time), keys);
        assert!(!controls(149, vec![]).advance);
        assert!(controls(150, vec![]).advance);
        let paused = controls(300, vec![Key::Space]);
        assert!(paused.paused);
        assert!(!paused.advance);
        assert!(!controls(1000, vec![]).advance);
        let step = controls(1001, vec![Key::Right, Key::G]);
        assert!(step.advance && step.paused && step.grayscale);
        assert!(!controls(1002, vec![]).advance);
        let resumed = controls(2000, vec![Key::Space]);
        assert!(!resumed.paused && !resumed.advance);
        assert!(!controls(2149, vec![Key::Right]).advance);
        assert!(controls(3000, vec![]).advance);
        assert!(!controls(3001, vec![]).advance);
    }
}
