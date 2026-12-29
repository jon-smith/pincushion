use super::{
    DAY, History, INTERVAL, Instant, Room, RunHistory, Sample, daily_ticks, describe, display,
    observe, storage,
};
use air_quality_core::history::Selection;
use pincushion_display::{
    Frame,
    window::{self, ProjectKey},
};
use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

struct Session<I> {
    history: RunHistory,
    rooms: I,
    at: u64,
    fault: bool,
    selection: Selection,
}

impl<I: Iterator<Item = Room>> Session<I> {
    fn new(rooms: I, history: RunHistory) -> Result<Self, String> {
        let mut session = Self {
            history,
            rooms,
            at: 0,
            fault: false,
            selection: Selection::Live,
        };
        session.record(0)?;
        Ok(session)
    }

    fn record(&mut self, at: u64) -> Result<(), String> {
        let room = self.rooms.next().ok_or("simulation scenario ended")?;
        let room = if self.fault { Room::Offline } else { room };
        let observation = observe(room, at % DAY).map_err(describe)?;
        self.history.record(Sample {
            at: Instant(at),
            observation,
        })?;
        self.at = at;
        self.selection = self
            .selection
            .available(&self.history.archive, self.history.session);
        Ok(())
    }

    fn advance(&mut self) -> Result<(), String> {
        let at = self
            .at
            .checked_add(INTERVAL.get())
            .ok_or("simulation time overflow")?;
        self.record(at)
    }

    fn next_session(&mut self) {
        self.selection = self
            .selection
            .next(&self.history.archive, self.history.session);
    }

    fn monitor(&self) -> Result<History, String> {
        let id = match self.selection {
            Selection::Live => self.history.session,
            Selection::Historical(id) => id,
        };
        self.history.monitor(id)
    }
}

fn session(history: RunHistory) -> Result<Session<impl Iterator<Item = Room>>, String> {
    let rooms = daily_ticks(Duration::from_secs(INTERVAL.get()))?
        .cycle()
        .map(|(_, &room)| room);
    Session::new(rooms, history)
}

fn render<C: display::Ink>(
    monitor: &History,
    selection: Selection,
    now: Instant,
    frame: &mut Frame<C>,
) -> Result<(), String> {
    match selection {
        Selection::Live => display::render(monitor, now, frame),
        Selection::Historical(id) => display::render_historical(monitor, id, frame),
    }
    .map_err(describe)
}

pub fn run(grayscale: bool, history: RunHistory, store: Option<&Path>) -> Result<(), String> {
    let mut session = session(history)?;
    let mut first_update = true;
    let mut storage_failed = false;
    window::run(
        "Air quality",
        &mut Frame::new(display::SIZE).map_err(describe)?,
        &mut Frame::four_levels(display::SIZE).map_err(describe)?,
        grayscale,
        Duration::from_millis(150),
        |controls, mono, gray| {
            if controls.keys.contains(&ProjectKey::F) {
                session.fault = !session.fault;
            }
            if controls.advance {
                session.advance()?;
            }
            if controls.keys.contains(&ProjectKey::L) {
                session.selection = Selection::Live;
            } else if controls.keys.contains(&ProjectKey::N) {
                session.next_session();
            }
            if (first_update || controls.advance)
                && let Some(path) = store
            {
                match storage::save(path, &session.history.archive) {
                    Ok(()) => storage_failed = false,
                    Err(error) => {
                        if !storage_failed {
                            let _ = writeln!(io::stderr().lock(), "{}: {error}", path.display());
                        }
                        storage_failed = true;
                    }
                }
            }
            first_update = false;
            let monitor = session.monitor()?;
            let now = Instant(session.at);
            if controls.grayscale {
                render(&monitor, session.selection, now, gray)?;
            } else {
                render(&monitor, session.selection, now, mono)?;
            }
            let minutes = session.at % DAY / 60;
            let playback = if controls.paused { "Paused" } else { "Playing" };
            let fault = if session.fault { "On" } else { "Off" };
            let view = match session.selection {
                Selection::Live => format!("Live {}", session.history.session.get()),
                Selection::Historical(id) => format!("Session {}", id.get()),
            };
            let storage = if storage_failed {
                " | Storage error"
            } else {
                ""
            };
            Ok(format!(
                "{view} | Day {} {:02}:{:02} | {playback} | Fault {fault}{storage} | N history · L live",
                session.at / DAY + 1,
                minutes / 60,
                minutes % 60
            ))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ARRIVAL, Observation, SensorError, simulate_history};
    use air_quality_core::history::{Archive, SessionId, StoredSample};
    use std::num::NonZeroU8;

    #[test]
    fn live_matches_headless_across_day_rollover() -> Result<(), String> {
        let mut live = session(RunHistory::new(Archive::new())?)?;
        for _ in 1..DAY / INTERVAL * 2 {
            live.advance()?;
        }
        let headless = simulate_history(NonZeroU8::new(2).expect("positive day count"))?;
        assert!(live.monitor()?.history().eq(headless.history()));
        Ok(())
    }

    #[test]
    fn forced_fault_does_not_shift_the_scripted_scenario() -> Result<(), String> {
        let mut live = session(RunHistory::new(Archive::new())?)?;
        for _ in 1..ARRIVAL / INTERVAL {
            live.advance()?;
        }
        live.fault = true;
        live.advance()?;
        assert_eq!(
            live.monitor()?
                .history()
                .last()
                .expect("recorded fault")
                .observation,
            Observation::Fault(SensorError::Communication)
        );
        live.fault = false;
        live.advance()?;
        assert_eq!(
            live.monitor()?
                .history()
                .last()
                .expect("recorded recovery")
                .observation,
            observe(Room::Occupied, ARRIVAL + INTERVAL.get()).map_err(describe)?
        );
        Ok(())
    }

    #[test]
    fn browsing_previous_session_does_not_stop_live_sampling() -> Result<(), String> {
        let mut archive = Archive::new();
        let previous = StoredSample {
            session: SessionId::FIRST,
            sample: Sample {
                at: Instant(1234),
                observation: Observation::Missing,
            },
        };
        archive.record(previous).map_err(describe)?;
        let mut live = session(RunHistory::new(archive)?)?;
        live.next_session();
        assert_eq!(live.selection, Selection::Historical(previous.session));
        live.advance()?;
        assert!(live.monitor()?.history().copied().eq([previous.sample]));
        live.next_session();
        assert_eq!(live.selection, Selection::Live);
        let monitor = live.monitor()?;
        assert!(monitor.history().map(|s| s.at.0).eq([0, INTERVAL.get()]));
        Ok(())
    }
}
