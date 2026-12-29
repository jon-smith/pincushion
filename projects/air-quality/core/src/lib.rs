//! Deterministic air-quality application state, independent of clocks and hardware.
#![no_std]
pub mod display;
pub mod history;
pub mod persistence;

use core::num::{NonZeroU16, NonZeroU64};

/// Seconds since the start of this session, not a persistent wall-clock timestamp.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Instant(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidMeasurement,
    ZeroCapacity,
    NonIncreasingTime,
    ClockWentBackwards,
    TimeOverflow,
}

/// CO₂ concentration in whole parts per million, inclusive range `1..=65_535`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Co2(NonZeroU16);

impl Co2 {
    pub fn from_ppm(ppm: u16) -> Result<Self, Error> {
        NonZeroU16::new(ppm)
            .map(Self)
            .ok_or(Error::InvalidMeasurement)
    }

    #[must_use]
    pub const fn ppm(self) -> u16 {
        self.0.get()
    }
}

/// Relative humidity in hundredths of a percent, inclusive range `0..=10_000`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Humidity(u16);

impl Humidity {
    pub const fn from_centipercent(value: u16) -> Result<Self, Error> {
        if value <= 10_000 {
            Ok(Self(value))
        } else {
            Err(Error::InvalidMeasurement)
        }
    }

    #[must_use]
    pub const fn centipercent(self) -> u16 {
        self.0
    }
}

/// Hundredths of a degree Celsius, inclusive range −273.15°C to 327.67°C.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Temperature(i16);

impl Temperature {
    pub const fn from_centi_celsius(value: i16) -> Result<Self, Error> {
        if value >= -27_315 {
            Ok(Self(value))
        } else {
            Err(Error::InvalidMeasurement)
        }
    }

    #[must_use]
    pub const fn centi_celsius(self) -> i16 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Measurement<T> {
    Valid(T),
    Missing,
    Invalid,
}

/// Fields describe one acquisition; unavailable fields never reuse earlier values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reading {
    pub co2: Measurement<Co2>,
    pub temperature: Measurement<Temperature>,
    pub humidity: Measurement<Humidity>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SensorError {
    Communication,
    InvalidData,
}

/// Use field states for partial readings and faults for acquisition-wide failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observation {
    Reading(Reading),
    Missing,
    Fault(SensorError),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sample {
    pub at: Instant,
    pub observation: Observation,
}

/// Fresh/stale describes acquisition age; each field retains its own validity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Missing,
    Fresh(Reading),
    Stale(Reading),
    Fault(SensorError),
}

/// Fixed storage of N events, including gaps and faults, oldest first.
///
/// Uses `N * size_of::<Option<Sample>>()` bytes for slots plus fixed metadata.
/// Insertion is O(N); memory use never grows. Capacity zero is rejected.
#[derive(Debug)]
pub struct Monitor<const N: usize> {
    history: [Option<Sample>; N],
    stale_after: NonZeroU64,
}

impl<const N: usize> Monitor<N> {
    pub const fn new(stale_after: NonZeroU64) -> Result<Self, Error> {
        if N == 0 {
            return Err(Error::ZeroCapacity);
        }
        Ok(Self {
            history: [None; N],
            stale_after,
        })
    }

    const fn latest(&self) -> Option<Sample> {
        self.history.last().copied().flatten()
    }

    /// Rejects duplicate or backwards event times without changing state.
    pub fn record(&mut self, sample: Sample) -> Result<(), Error> {
        if self.latest().is_some_and(|latest| sample.at <= latest.at) {
            return Err(Error::NonIncreasingTime);
        }
        self.history.rotate_left(1);
        if let Some(slot) = self.history.last_mut() {
            *slot = Some(sample);
        }
        Ok(())
    }

    /// Yields retained events oldest first, including missing readings and faults.
    pub fn history(&self) -> impl Iterator<Item = &Sample> {
        self.history.iter().flatten()
    }

    /// Faults and missing observations replace the current status, not prior history.
    /// A reading becomes stale at exactly `stale_after` seconds after acquisition.
    pub fn status(&self, now: Instant) -> Result<Status, Error> {
        let Some(latest) = self.latest() else {
            return Ok(Status::Missing);
        };
        let age = now
            .0
            .checked_sub(latest.at.0)
            .ok_or(Error::ClockWentBackwards)?;
        Ok(match latest.observation {
            Observation::Missing => Status::Missing,
            Observation::Fault(error) => Status::Fault(error),
            Observation::Reading(reading) if age >= self.stale_after.get() => {
                Status::Stale(reading)
            }
            Observation::Reading(reading) => Status::Fresh(reading),
        })
    }

    /// Sample-weighted mean of retained valid CO₂ values, rounded down.
    /// Missing/invalid CO₂, gaps, and faults are excluded, without interpolation.
    #[must_use]
    pub fn mean_co2(&self) -> Option<Co2> {
        let (sum, count) = self
            .history()
            .fold((0_u128, 0_u128), |(sum, count), sample| {
                if let Observation::Reading(Reading {
                    co2: Measurement::Valid(co2),
                    ..
                }) = sample.observation
                {
                    (sum + u128::from(co2.ppm()), count + 1)
                } else {
                    (sum, count)
                }
            });
        let mean = sum.checked_div(count)?;
        Co2::from_ppm(u16::try_from(mean).ok()?).ok()
    }
}

/// Caller-supplied time must be monotonic. Late attempts do not cause catch-up bursts.
#[derive(Debug)]
pub struct Sampling {
    interval: NonZeroU64,
    next: Instant,
    last: Option<Instant>,
}

impl Sampling {
    #[must_use]
    pub const fn new(first: Instant, interval: NonZeroU64) -> Self {
        Self {
            interval,
            next: first,
            last: None,
        }
    }

    pub fn is_due(&self, now: Instant) -> Result<bool, Error> {
        if self.last.is_some_and(|last| now < last) {
            return Err(Error::ClockWentBackwards);
        }
        Ok(now >= self.next)
    }

    /// Call after every attempt, including missing readings and sensor errors.
    /// Supply the time the attempt completed; the next deadline is one interval later.
    ///
    /// Returns false if not due. Overflow leaves the schedule unchanged.
    pub fn attempted(&mut self, now: Instant) -> Result<bool, Error> {
        if !self.is_due(now)? {
            return Ok(false);
        }
        let next = now
            .0
            .checked_add(self.interval.get())
            .ok_or(Error::TimeOverflow)?;
        self.next = Instant(next);
        self.last = Some(now);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn seconds(value: u64) -> NonZeroU64 {
        NonZeroU64::new(value).expect("fixture duration should be nonzero")
    }

    fn reading(ppm: u16) -> Reading {
        Reading {
            co2: Measurement::Valid(Co2::from_ppm(ppm).expect("fixture CO₂ should be positive")),
            temperature: Measurement::Valid(
                Temperature::from_centi_celsius(-125)
                    .expect("fixture temperature should be above absolute zero"),
            ),
            humidity: Measurement::Valid(
                Humidity::from_centipercent(4500).expect("fixture humidity should be within range"),
            ),
        }
    }

    const fn sample(at: u64, observation: Observation) -> Sample {
        Sample {
            at: Instant(at),
            observation,
        }
    }

    #[test]
    fn measurement_boundaries_preserve_units() {
        assert_eq!(Co2::from_ppm(0), Err(Error::InvalidMeasurement));
        assert_eq!(
            Co2::from_ppm(u16::MAX)
                .expect("maximum representable CO₂ should be accepted")
                .ppm(),
            u16::MAX
        );
        for value in [-27_315, -27_314, -125, 0, i16::MAX] {
            assert_eq!(
                Temperature::from_centi_celsius(value)
                    .expect("temperature within the available range should be accepted")
                    .centi_celsius(),
                value
            );
        }
        for value in [i16::MIN, -27_316] {
            assert_eq!(
                Temperature::from_centi_celsius(value),
                Err(Error::InvalidMeasurement)
            );
        }
        for value in [0, 10_000] {
            assert_eq!(
                Humidity::from_centipercent(value)
                    .expect("humidity at either boundary should be accepted")
                    .centipercent(),
                value
            );
        }
        assert_eq!(
            Humidity::from_centipercent(10_001),
            Err(Error::InvalidMeasurement)
        );
        assert_eq!(
            Humidity::from_centipercent(u16::MAX),
            Err(Error::InvalidMeasurement)
        );
    }

    #[test]
    fn gaps_faults_and_recovery_are_retained_in_order() {
        let mut monitor =
            Monitor::<3>::new(seconds(10)).expect("nonzero history capacity should be accepted");
        assert_eq!(monitor.status(Instant(0)), Ok(Status::Missing));
        assert_eq!(monitor.mean_co2(), None);
        monitor
            .record(sample(0, Observation::Reading(reading(800))))
            .expect("initial reading should be accepted");
        assert_eq!(monitor.status(Instant(9)), Ok(Status::Fresh(reading(800))));
        assert_eq!(monitor.status(Instant(10)), Ok(Status::Stale(reading(800))));
        monitor
            .record(sample(20, Observation::Missing))
            .expect("missing observation should be retained");
        assert_eq!(monitor.status(Instant(20)), Ok(Status::Missing));
        monitor
            .record(sample(30, Observation::Fault(SensorError::Communication)))
            .expect("sensor fault should be retained");
        assert_eq!(
            monitor.status(Instant(30)),
            Ok(Status::Fault(SensorError::Communication))
        );
        assert_eq!(
            monitor
                .mean_co2()
                .expect("retained reading should contribute to the mean")
                .ppm(),
            800
        );
        let recovered = sample(100, Observation::Reading(reading(1200)));
        monitor
            .record(recovered)
            .expect("reading after a fault should be accepted");
        assert_eq!(
            monitor.status(Instant(100)),
            Ok(Status::Fresh(reading(1200)))
        );
        assert!(monitor.history().copied().eq([
            sample(20, Observation::Missing),
            sample(30, Observation::Fault(SensorError::Communication)),
            recovered,
        ]));
        assert_eq!(
            monitor
                .mean_co2()
                .expect("mean should include only the retained reading")
                .ppm(),
            1200
        );
    }

    #[test]
    fn invalid_time_leaves_history_unchanged() {
        let mut monitor =
            Monitor::<1>::new(seconds(1)).expect("nonzero history capacity should be accepted");
        let first = sample(10, Observation::Reading(reading(500)));
        monitor
            .record(first)
            .expect("initial reading should be accepted");
        for at in [9, 10] {
            assert_eq!(
                monitor.record(sample(at, Observation::Missing)),
                Err(Error::NonIncreasingTime)
            );
        }
        assert!(monitor.history().copied().eq([first]));
        assert_eq!(monitor.status(Instant(9)), Err(Error::ClockWentBackwards));
        monitor
            .record(sample(u64::MAX, Observation::Missing))
            .expect("maximum timestamp should be accepted");
        assert_eq!(monitor.status(Instant(u64::MAX)), Ok(Status::Missing));
        assert!(matches!(
            Monitor::<0>::new(seconds(1)),
            Err(Error::ZeroCapacity)
        ));
    }

    #[test]
    fn mean_is_sample_weighted_bounded_and_excludes_missing_data() {
        let mut monitor =
            Monitor::<4>::new(seconds(10)).expect("nonzero history capacity should be accepted");
        for (at, ppm) in [(0, u16::MAX), (1, u16::MAX), (1000, 1)] {
            monitor
                .record(sample(at, Observation::Reading(reading(ppm))))
                .expect("reading with an increasing timestamp should be accepted");
        }
        monitor
            .record(sample(1001, Observation::Missing))
            .expect("missing observation should be retained");
        assert_eq!(
            monitor
                .mean_co2()
                .expect("successful readings should produce a mean")
                .ppm(),
            43_690
        );
        for at in 1002..1006 {
            monitor
                .record(sample(at, Observation::Missing))
                .expect("missing observation should be retained");
        }
        assert_eq!(monitor.mean_co2(), None);
    }

    #[test]
    fn mean_rounds_fractional_ppm_down() {
        let mut monitor =
            Monitor::<2>::new(seconds(10)).expect("nonzero history capacity should be accepted");
        for (at, ppm) in [(0, 1), (1, 2)] {
            monitor
                .record(sample(at, Observation::Reading(reading(ppm))))
                .expect("reading with an increasing timestamp should be accepted");
        }
        assert_eq!(
            monitor
                .mean_co2()
                .expect("readings should produce a mean")
                .ppm(),
            1
        );
    }

    #[test]
    fn late_sampling_advances_deadline_without_catch_up_bursts() {
        let mut sampling = Sampling::new(Instant(10), seconds(5));
        assert_eq!(sampling.attempted(Instant(9)), Ok(false));
        assert_eq!(sampling.is_due(Instant(10)), Ok(true));
        assert_eq!(sampling.attempted(Instant(10)), Ok(true));
        assert_eq!(sampling.attempted(Instant(10)), Ok(false));
        assert_eq!(sampling.is_due(Instant(14)), Ok(false));
        assert_eq!(sampling.attempted(Instant(100)), Ok(true));
        assert_eq!(sampling.is_due(Instant(104)), Ok(false));
        assert_eq!(sampling.is_due(Instant(105)), Ok(true));
        assert_eq!(
            sampling.attempted(Instant(99)),
            Err(Error::ClockWentBackwards)
        );
        assert_eq!(sampling.is_due(Instant(105)), Ok(true));
    }

    #[test]
    fn sampling_overflow_is_reported_without_mutation() {
        let mut sampling = Sampling::new(Instant(0), seconds(5));
        assert_eq!(
            sampling.attempted(Instant(u64::MAX)),
            Err(Error::TimeOverflow)
        );
        assert_eq!(sampling.attempted(Instant(u64::MAX - 5)), Ok(true));
        assert_eq!(sampling.is_due(Instant(u64::MAX - 1)), Ok(false));
        assert_eq!(sampling.is_due(Instant(u64::MAX)), Ok(true));
    }

    #[test]
    fn partial_readings_preserve_field_states_through_staleness_and_recovery() {
        let mut monitor =
            Monitor::<3>::new(seconds(10)).expect("nonzero history capacity should be accepted");
        let partial = Reading {
            co2: Measurement::Missing,
            temperature: Measurement::Valid(
                Temperature::from_centi_celsius(-125)
                    .expect("fixture temperature should be above absolute zero"),
            ),
            humidity: Measurement::Invalid,
        };
        monitor
            .record(sample(0, Observation::Reading(partial)))
            .expect("partial reading should be accepted");
        assert_eq!(monitor.status(Instant(0)), Ok(Status::Fresh(partial)));
        assert_eq!(monitor.status(Instant(10)), Ok(Status::Stale(partial)));
        assert_eq!(monitor.mean_co2(), None);
        let recovered = Reading {
            temperature: Measurement::Missing,
            ..reading(800)
        };
        monitor
            .record(sample(11, Observation::Reading(recovered)))
            .expect("individual fields should recover independently");
        assert_eq!(monitor.status(Instant(11)), Ok(Status::Fresh(recovered)));
        assert!(monitor.history().copied().eq([
            sample(0, Observation::Reading(partial)),
            sample(11, Observation::Reading(recovered)),
        ]));
        assert_eq!(monitor.mean_co2(), Co2::from_ppm(800).ok());
    }

    #[test]
    fn mean_uses_valid_co2_independently_of_other_fields() {
        let mut monitor =
            Monitor::<3>::new(seconds(10)).expect("nonzero history capacity should be accepted");
        let valid_co2 = Reading {
            temperature: Measurement::Invalid,
            humidity: Measurement::Missing,
            ..reading(800)
        };
        let missing_co2 = Reading {
            co2: Measurement::Missing,
            ..reading(1200)
        };
        let invalid_co2 = Reading {
            co2: Measurement::Invalid,
            ..reading(1200)
        };
        for (at, value) in [(0, valid_co2), (1, missing_co2), (2, invalid_co2)] {
            monitor
                .record(sample(at, Observation::Reading(value)))
                .expect("partial reading should be retained");
        }
        assert_eq!(monitor.mean_co2(), Co2::from_ppm(800).ok());
        let unavailable = Reading {
            co2: Measurement::Invalid,
            temperature: Measurement::Missing,
            humidity: Measurement::Invalid,
        };
        monitor
            .record(sample(3, Observation::Reading(unavailable)))
            .expect("acquisition with no valid fields should preserve field states");
        assert_eq!(monitor.mean_co2(), None);
        assert_eq!(monitor.status(Instant(3)), Ok(Status::Fresh(unavailable)));
    }
}
