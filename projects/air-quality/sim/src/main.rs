use air_quality_core::{
    Co2, Error, Humidity, Instant, Measurement, Monitor, Observation, Reading, Sample, Sampling,
    SensorError, Temperature, display,
    history::{Archive, SessionId, StoredSample},
};
use pincushion_display::{Frame, preview};
use pincushion_sim::scenario;
use std::path::{Path, PathBuf};
use std::{
    io::{self, Write},
    num::{NonZeroU8, NonZeroU64},
    time::Duration,
};

const ARRIVAL: u64 = 8 * 3600;
const DAY: u64 = 86_400;
const INTERVAL: NonZeroU64 = NonZeroU64::new(300).expect("five minutes is positive");
type History = Monitor<288>;
const ARCHIVE_CAPACITY: usize = 1152;
type RetainedHistory = Archive<ARCHIVE_CAPACITY>;

mod storage;

struct RunHistory {
    archive: RetainedHistory,
    session: SessionId,
}

impl RunHistory {
    fn new(archive: RetainedHistory) -> Result<Self, String> {
        let session = archive.next_session().map_err(describe)?;
        Ok(Self { archive, session })
    }

    fn record(&mut self, sample: Sample) -> Result<(), String> {
        self.archive
            .record(StoredSample {
                session: self.session,
                sample,
            })
            .map_err(describe)
    }

    fn monitor(&self, session: SessionId) -> Result<History, String> {
        self.archive.monitor(session, INTERVAL).map_err(describe)
    }
}

const DAILY_CHANGES: [(Duration, Room); 4] = [
    (Duration::from_secs(ARRIVAL), Room::Occupied),
    (Duration::from_hours(12), Room::Missing),
    (Duration::from_mins(725), Room::Offline),
    (Duration::from_mins(735), Room::Normal),
];

#[cfg(feature = "window")]
mod live;

#[derive(Clone, Copy)]
enum Room {
    Normal,
    Occupied,
    Missing,
    Offline,
}

fn observe(room: Room, seconds_today: u64) -> Result<Observation, Error> {
    let ppm = match room {
        Room::Normal => 450,
        Room::Occupied => {
            450 + u16::try_from(seconds_today.saturating_sub(ARRIVAL) / 60)
                .map_err(|_| Error::TimeOverflow)?
                * 4
        }
        Room::Missing => return Ok(Observation::Missing),
        Room::Offline => return Ok(Observation::Fault(SensorError::Communication)),
    };
    Ok(Observation::Reading(Reading {
        co2: Measurement::Valid(Co2::from_ppm(ppm)?),
        temperature: Measurement::Valid(Temperature::from_centi_celsius(2080)?),
        humidity: Measurement::Valid(Humidity::from_centipercent(4600)?),
    }))
}

fn describe(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

fn daily_ticks(
    step: Duration,
) -> Result<impl Iterator<Item = (Duration, &'static Room)> + Clone, String> {
    scenario(
        step,
        Duration::from_secs(DAY),
        &Room::Normal,
        &DAILY_CHANGES,
    )
    .map_err(describe)
}

fn simulate(days: NonZeroU8, history: &mut RunHistory) -> Result<(), String> {
    let mut sampling = Sampling::new(Instant(0), INTERVAL);
    for day in 0..days.get() {
        for (elapsed, &room) in daily_ticks(Duration::from_mins(1))? {
            let at = Instant(u64::from(day) * DAY + elapsed.as_secs());
            if sampling.is_due(at).map_err(describe)? {
                let observation = observe(room, elapsed.as_secs()).map_err(describe)?;
                history.record(Sample { at, observation })?;
                sampling.attempted(at).map_err(describe)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
fn simulate_history(days: NonZeroU8) -> Result<History, String> {
    let mut history = RunHistory::new(Archive::new())?;
    simulate(days, &mut history)?;
    history.monitor(history.session)
}

fn write_observation(mut out: impl Write, observation: Observation) -> io::Result<()> {
    match observation {
        Observation::Reading(reading) => match reading.co2 {
            Measurement::Valid(co2) => writeln!(out, "{} ppm", co2.ppm()),
            Measurement::Missing => writeln!(out, "missing CO₂"),
            Measurement::Invalid => writeln!(out, "invalid CO₂"),
        },
        Observation::Fault(error) => writeln!(out, "{error:?} fault"),
        Observation::Missing => writeln!(out, "missing"),
    }
}

fn write_report(mut out: impl Write, days: NonZeroU8, monitor: &History) -> io::Result<()> {
    writeln!(out, "{days} simulated day(s), last 24 hours:")?;
    for sample in monitor.history() {
        let minute = sample.at.0 % DAY / 60;
        write!(out, "{:02}:{:02} ", minute / 60, minute % 60)?;
        write_observation(&mut out, sample.observation)?;
    }
    if let Some(mean) = monitor.mean_co2() {
        writeln!(out, "Mean CO₂: {} ppm", mean.ppm())?;
    }
    Ok(())
}

fn export_dashboard<C: display::Ink>(
    monitor: &History,
    now: Instant,
    mut frame: Frame<C>,
    path: &Path,
) -> Result<(), String> {
    display::render(monitor, now, &mut frame).map_err(describe)?;
    frame.save(path).map_err(describe)
}

fn preview_dashboard(
    monitor: &History,
    now: Instant,
    gray: bool,
    show: bool,
    store: Option<&Path>,
) -> Result<(), String> {
    std::fs::create_dir_all("simulator-output").map_err(describe)?;
    let path = Path::new(if gray {
        "simulator-output/air-quality-gray.png"
    } else {
        "simulator-output/air-quality.png"
    });
    if let Some(store) = store
        && let (Ok(history_path), Ok(image_path)) = (store.canonicalize(), path.canonicalize())
        && history_path == image_path
    {
        return Err("history and dashboard output must use different paths".into());
    }
    if gray {
        export_dashboard(
            monitor,
            now,
            Frame::four_levels(display::SIZE).map_err(describe)?,
            path,
        )?;
    } else {
        export_dashboard(
            monitor,
            now,
            Frame::new(display::SIZE).map_err(describe)?,
            path,
        )?;
    }
    if show {
        preview(path).map_err(describe)?;
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut days = None;
    let mut export = false;
    let mut show = false;
    let mut live = false;
    let mut gray = false;
    let mut store = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--gray") => gray = true,
            Some("--png") => export = true,
            Some("--preview") => show = true,
            Some("--live") => live = true,
            Some("--store") if store.is_none() => {
                let path = args.next().ok_or("--store requires a file path")?;
                if path.to_str().is_some_and(|value| value.starts_with("--")) {
                    return Err("--store requires a file path".into());
                }
                store = Some(PathBuf::from(path));
            }
            Some(value) if days.is_none() => {
                days = Some(
                    value
                        .parse()
                        .map_err(|_| "expected a day count from 1 to 255")?,
                );
            }
            _ => {
                return Err(
                    "usage: air-quality-sim [days 1-255] [--png] [--preview] [--gray] [--live] [--store PATH]"
                        .into(),
                );
            }
        }
    }
    if live && (days.is_some() || export || show) {
        return Err(
            "--live accepts --gray and --store PATH and runs continuously until closed".into(),
        );
    }
    #[cfg(not(feature = "window"))]
    if live {
        return Err("enable the window feature with --features window".into());
    }
    let archive = match store.as_deref() {
        Some(path) => {
            storage::load(path).map_err(|error| format!("{}: {error}", path.display()))?
        }
        None => Archive::new(),
    };
    let mut history = RunHistory::new(archive)?;
    #[cfg(feature = "window")]
    if live {
        return live::run(gray, history, store.as_deref());
    }
    let days = days.unwrap_or(NonZeroU8::MIN);
    simulate(days, &mut history)?;
    if let Some(path) = store.as_deref() {
        storage::save(path, &history.archive)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    let monitor = history.monitor(history.session)?;
    if export || show || gray {
        let now = Instant(u64::from(days.get()) * DAY - INTERVAL.get());
        return preview_dashboard(&monitor, now, gray, show, store.as_deref());
    }
    report_result(write_report(io::stdout().lock(), days, &monitor))
}

fn report_result(result: io::Result<()>) -> Result<(), String> {
    match result {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_distinguishes_missing_and_invalid_co2() -> Result<(), Error> {
        let mut history = History::new(INTERVAL)?;
        for (at, co2) in [(0, Measurement::Missing), (300, Measurement::Invalid)] {
            let reading = Reading {
                co2,
                temperature: Measurement::Missing,
                humidity: Measurement::Missing,
            };
            history.record(Sample {
                at: Instant(at),
                observation: Observation::Reading(reading),
            })?;
        }
        let mut output = Vec::new();
        write_report(&mut output, NonZeroU8::MIN, &history)
            .expect("writing to memory should succeed");
        let report = String::from_utf8(output).expect("report should be UTF-8");
        assert!(report.contains("00:00 missing CO₂"));
        assert!(report.contains("00:05 invalid CO₂"));
        Ok(())
    }

    #[test]
    fn second_day_repeats_the_scenario_and_evicts_the_first_day() {
        let first = simulate_history(NonZeroU8::MIN).expect("one day should run");
        let second = simulate_history(NonZeroU8::new(2).expect("two days is positive"))
            .expect("two days should run");
        assert_eq!(second.history().count(), 288);
        assert!(
            first
                .history()
                .copied()
                .map(|mut sample| {
                    sample.at.0 += DAY;
                    sample
                })
                .eq(second.history().copied())
        );
        let at = |minute| {
            second
                .history()
                .find(|s| s.at.0 == DAY + minute * 60_u64)
                .expect("scheduled sample")
                .observation
        };
        let ppm = |minute| match at(minute) {
            Observation::Reading(Reading {
                co2: Measurement::Valid(value),
                ..
            }) => Some(value.ppm()),
            _ => None,
        };
        assert_eq!(ppm(0), Some(450));
        assert_eq!(ppm(715), Some(1390));
        assert_eq!(at(720), Observation::Missing);
        assert_eq!(at(725), Observation::Fault(SensorError::Communication));
        assert_eq!(ppm(735), Some(450));
    }
}
