use super::{
    DAY, History, INTERVAL, Instant, Room, Sample, daily_ticks, describe, display, observe,
};
use pincushion_display::{
    Frame,
    window::{self, ProjectKey},
};
use std::time::Duration;

struct Session<I> {
    monitor: History,
    rooms: I,
    at: u64,
    fault: bool,
}

impl<I: Iterator<Item = Room>> Session<I> {
    fn new(rooms: I) -> Result<Self, String> {
        let mut session = Self {
            monitor: History::new(INTERVAL).map_err(describe)?,
            rooms,
            at: 0,
            fault: false,
        };
        session.record(0)?;
        Ok(session)
    }

    fn record(&mut self, at: u64) -> Result<(), String> {
        let room = self.rooms.next().ok_or("simulation scenario ended")?;
        let room = if self.fault { Room::Offline } else { room };
        let observation = observe(room, at % DAY).map_err(describe)?;
        self.monitor
            .record(Sample {
                at: Instant(at),
                observation,
            })
            .map_err(describe)?;
        self.at = at;
        Ok(())
    }

    fn advance(&mut self) -> Result<(), String> {
        let at = self
            .at
            .checked_add(INTERVAL.get())
            .ok_or("simulation time overflow")?;
        self.record(at)
    }
}

fn session() -> Result<Session<impl Iterator<Item = Room>>, String> {
    let rooms = daily_ticks(Duration::from_secs(INTERVAL.get()))?
        .cycle()
        .map(|(_, &room)| room);
    Session::new(rooms)
}

pub fn run(grayscale: bool) -> Result<(), String> {
    let mut session = session()?;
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
            let now = Instant(session.at);
            if controls.grayscale {
                display::render(&session.monitor, now, gray).map_err(describe)?;
            } else {
                display::render(&session.monitor, now, mono).map_err(describe)?;
            }
            let minutes = session.at % DAY / 60;
            let playback = if controls.paused { "Paused" } else { "Playing" };
            let fault = if session.fault { "On" } else { "Off" };
            Ok(format!(
                "Day {} {:02}:{:02} | {playback} | Fault {fault} | Space pause · Right step · G palette · F fault",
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
    use crate::{ARRIVAL, Observation, SensorError, simulate};
    use std::num::NonZeroU8;

    #[test]
    fn live_matches_headless_across_day_rollover() -> Result<(), String> {
        let mut live = session()?;
        for _ in 1..DAY / INTERVAL * 2 {
            live.advance()?;
        }
        let headless = simulate(NonZeroU8::new(2).expect("positive day count"))?;
        assert!(live.monitor.history().eq(headless.history()));
        Ok(())
    }

    #[test]
    fn forced_fault_does_not_shift_the_scripted_scenario() -> Result<(), String> {
        let mut live = session()?;
        for _ in 1..ARRIVAL / INTERVAL {
            live.advance()?;
        }
        live.fault = true;
        live.advance()?;
        assert_eq!(
            live.monitor
                .history()
                .last()
                .expect("recorded fault")
                .observation,
            Observation::Fault(SensorError::Communication)
        );
        live.fault = false;
        live.advance()?;
        assert_eq!(
            live.monitor
                .history()
                .last()
                .expect("recorded recovery")
                .observation,
            observe(Room::Occupied, ARRIVAL + INTERVAL.get()).map_err(describe)?
        );
        Ok(())
    }
}
