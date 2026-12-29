//! Air-quality dashboard for monochrome and four-level e-ink.
use super::{Instant, Measurement, Monitor, Observation, Reading, Status, history::SessionId};
use embedded_graphics::{
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_8X13_BOLD, FONT_10X20},
    },
    pixelcolor::{BinaryColor, Gray2},
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Baseline, Text},
};
use heapless::{String, format};

/// Keep text and data black even on panels with intermediate tones.
pub trait Ink: PixelColor {
    const PAPER: Self;
    const TEXT: Self;
    const RULE: Self;
    const GRID: Self;
}

impl Ink for BinaryColor {
    const PAPER: Self = Self::Off;
    const TEXT: Self = Self::On;
    const RULE: Self = Self::On;
    const GRID: Self = Self::On;
}

impl Ink for Gray2 {
    const PAPER: Self = Self::new(3);
    const TEXT: Self = Self::new(0);
    const RULE: Self = Self::new(1);
    const GRID: Self = Self::new(2);
}

pub const SIZE: Size = Size::new(400, 300);
const DAY: u64 = 86400;
type Label = String<32>;

fn label<D: DrawTarget<Color: Ink>>(
    target: &mut D,
    x: i32,
    y: i32,
    text: &str,
    large: bool,
) -> Result<(), D::Error> {
    let font = if large { &FONT_10X20 } else { &FONT_8X13_BOLD };
    Text::with_baseline(
        text,
        Point::new(x, y),
        MonoTextStyle::new(font, D::Color::TEXT),
        Baseline::Top,
    )
    .draw(target)?;
    Ok(())
}

struct Zoom<'a, D>(&'a mut D);
impl<D> OriginDimensions for Zoom<'_, D> {
    fn size(&self) -> Size {
        Size::new(64, 20)
    }
}
impl<D: DrawTarget<Color: Ink>> DrawTarget for Zoom<'_, D> {
    type Color = D::Color;
    type Error = D::Error;
    fn draw_iter<I: IntoIterator<Item = Pixel<D::Color>>>(
        &mut self,
        pixels: I,
    ) -> Result<(), D::Error> {
        for Pixel(p, color) in pixels {
            self.0.fill_solid(
                &Rectangle::new(Point::new(13, 38) + p * 3, Size::new(3, 3)),
                color,
            )?;
        }
        Ok(())
    }
}

fn field<T>(value: Measurement<T>, show: impl FnOnce(T) -> Label) -> Label {
    match value {
        Measurement::Valid(v) => show(v),
        Measurement::Invalid => format!("ERR").unwrap_or_default(),
        Measurement::Missing => format!("--").unwrap_or_default(),
    }
}

const fn ppm(observation: Observation) -> Option<u16> {
    if let Observation::Reading(Reading {
        co2: Measurement::Valid(value),
        ..
    }) = observation
    {
        Some(value.ppm())
    } else {
        None
    }
}

/// Draws the last 24 hours relative to `now`. Missing values and
/// intervals longer than the stale threshold break the line.
/// A timestamp before the latest observation displays a clock error.
pub fn render<const N: usize, D: DrawTarget<Color: Ink>>(
    monitor: &Monitor<N>,
    now: Instant,
    target: &mut D,
) -> Result<(), D::Error> {
    render_snapshot(monitor, now, None, target)
}

/// Draws a retained session at its last observation, not the current clock.
pub fn render_historical<const N: usize, D: DrawTarget<Color: Ink>>(
    monitor: &Monitor<N>,
    session: SessionId,
    target: &mut D,
) -> Result<(), D::Error> {
    let end = monitor
        .history()
        .last()
        .map_or(Instant(0), |sample| sample.at);
    render_snapshot(monitor, end, Some(session), target)
}

fn render_snapshot<const N: usize, D: DrawTarget<Color: Ink>>(
    monitor: &Monitor<N>,
    now: Instant,
    session: Option<SessionId>,
    target: &mut D,
) -> Result<(), D::Error> {
    target.clear(D::Color::PAPER)?;
    let (state, current) = match monitor.status(now) {
        Ok(Status::Fresh(r)) => (
            if session.is_some() {
                "LAST READING"
            } else {
                "CURRENT"
            },
            Some(r),
        ),
        Ok(Status::Stale(r)) => ("STALE", Some(r)),
        Ok(Status::Fault(_)) => ("SENSOR FAULT", None),
        Ok(Status::Missing) => ("NO READING", None),
        Err(_) => ("CLOCK ERROR", None),
    };
    let heading: Label = session.map_or_else(
        || format!("INDOOR AIR").unwrap_or_default(),
        |id| format!("SESSION {}", id.get()).unwrap_or_default(),
    );
    label(target, 14, 10, &heading, false)?;
    label(
        target,
        386 - 8 * i32::try_from(state.len()).unwrap_or_default(),
        10,
        state,
        false,
    )?;
    for y in [30, 107, 270] {
        target.fill_solid(
            &Rectangle::new(Point::new(14, y), Size::new(372, 2)),
            D::Color::RULE,
        )?;
    }
    let co2 = field(current.map_or(Measurement::Missing, |r| r.co2), |v| {
        format!("{}", v.ppm()).unwrap_or_default()
    });
    label(&mut Zoom(target), 0, 0, &co2, true)?;
    let units_x = 18 + 30 * i32::try_from(co2.len()).unwrap_or_default();
    label(target, units_x, 67, "ppm CO2", false)?;
    let temp = field(
        current.map_or(Measurement::Missing, |r| r.temperature),
        |v| {
            let t = v.centi_celsius();
            let sign = if t < 0 { "-" } else { "" };
            format!(
                "{sign}{}.{:02} C",
                t.unsigned_abs() / 100,
                t.unsigned_abs() % 100
            )
            .unwrap_or_default()
        },
    );
    let humidity = field(current.map_or(Measurement::Missing, |r| r.humidity), |v| {
        format!("{}.{:02} %", v.centipercent() / 100, v.centipercent() % 100).unwrap_or_default()
    });
    label(target, 240, 46, "TEMP", false)?;
    label(target, 240, 76, "RH", false)?;
    label(target, 286, 42, &temp, true)?;
    label(target, 286, 72, &humidity, true)?;
    label(target, 14, 118, "CO2 / PPM", false)?;
    label(target, 314, 118, "LAST 24 H", false)?;
    chart(monitor, now, session.is_some(), target)
}

fn chart<const N: usize, D: DrawTarget<Color: Ink>>(
    monitor: &Monitor<N>,
    now: Instant,
    historical: bool,
    target: &mut D,
) -> Result<(), D::Error> {
    let events = || {
        monitor.history().filter_map(|s| {
            let age = now.0.checked_sub(s.at.0)?;
            (age < DAY).then_some((age, ppm(s.observation)))
        })
    };
    let mut low = 400;
    let mut high = 1000;
    for value in events().filter_map(|(_, v)| v) {
        low = low.min(value);
        high = high.max(value);
    }
    for (y, value) in [(149, high), (251, low)] {
        let text: Label = format!("{value}").unwrap_or_default();
        label(target, 14, y - 6, &text, false)?;
        for x in (60..386).step_by(if D::Color::GRID == D::Color::TEXT {
            5
        } else {
            1
        }) {
            Pixel(Point::new(x, y), D::Color::GRID).draw(target)?;
        }
    }
    let mut previous = None;
    let mut previous_age = 0_u64;
    let mut empty = true;
    for (age, value) in events() {
        let Some(value) = value else {
            previous = None;
            continue;
        };
        empty = false;
        let x = 385 - i32::try_from(age * 325 / DAY).unwrap_or_default();
        let y = 251 - i32::from(value - low) * 102 / i32::from(high - low);
        let point = Point::new(x, y);
        if previous_age.saturating_sub(age) > monitor.stale_after.get() {
            previous = None;
        }
        previous_age = age;
        Line::new(previous.unwrap_or(point), point)
            .into_styled(PrimitiveStyle::with_stroke(D::Color::TEXT, 2))
            .draw(target)?;
        previous = Some(point);
    }
    if empty {
        label(target, 167, 194, "NO CO2 DATA", false)?;
    }
    for (x, name) in [
        (60, "-24h"),
        (206, "-12h"),
        (361, if historical { "END" } else { "NOW" }),
    ] {
        label(target, x, 279, name, false)?;
    }
    Ok(())
}
