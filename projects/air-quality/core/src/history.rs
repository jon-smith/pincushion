//! Retained observations across boots, without assuming a wall clock.
use crate::{Error, Monitor, Sample};
use core::num::{NonZeroU32, NonZeroU64};
use heapless::Deque;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SessionId(NonZeroU32);

impl SessionId {
    pub const FIRST: Self = Self(NonZeroU32::MIN);

    #[must_use]
    pub const fn new(value: u32) -> Option<Self> {
        match NonZeroU32::new(value) {
            Some(id) => Some(Self(id)),
            None => None,
        }
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }

    fn next(self) -> Result<Self, HistoryError> {
        self.get()
            .checked_add(1)
            .and_then(Self::new)
            .ok_or(HistoryError::SessionOverflow)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoredSample {
    pub session: SessionId,
    pub sample: Sample,
}

#[derive(Debug, Eq, PartialEq)]
pub enum HistoryError {
    OutOfOrder,
    SessionOverflow,
    Capacity,
}

/// Fixed-capacity ring of observations, oldest first. N must be positive.
/// Uses `N * size_of::<StoredSample>()` bytes plus ring metadata.
pub struct Archive<const N: usize> {
    records: Deque<StoredSample, N>,
}

impl<const N: usize> Default for Archive<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Archive<N> {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            records: Deque::new(),
        }
    }

    /// IDs increase across retained sessions. Boots without observations are not stored.
    pub fn next_session(&self) -> Result<SessionId, HistoryError> {
        self.records
            .back()
            .map_or(Ok(SessionId::FIRST), |stored| stored.session.next())
    }

    /// Strict ordering within a session; a greater session ID may restart elapsed time.
    /// When full, evicts the oldest observation, regardless of session.
    pub fn record(&mut self, stored: StoredSample) -> Result<(), HistoryError> {
        if self.records.back().is_some_and(|last| {
            (stored.session, stored.sample.at) <= (last.session, last.sample.at)
        }) {
            return Err(HistoryError::OutOfOrder);
        }
        if self.records.is_full() {
            self.records.pop_front();
        }
        self.records
            .push_back(stored)
            .map_err(|_| HistoryError::Capacity)
    }

    pub fn records(&self) -> impl DoubleEndedIterator<Item = &StoredSample> + ExactSizeIterator {
        self.records.iter()
    }

    /// Reconstructs only the selected session's latest M observations.
    pub fn monitor<const M: usize>(
        &self,
        session: SessionId,
        stale_after: NonZeroU64,
    ) -> Result<Monitor<M>, Error> {
        let mut monitor = Monitor::new(stale_after)?;
        let samples = self
            .records()
            .rev()
            .filter(|record| record.session == session);
        for (slot, stored) in monitor.history.iter_mut().rev().zip(samples) {
            *slot = Some(stored.sample);
        }
        Ok(monitor)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Selection {
    #[default]
    Live,
    Historical(SessionId),
}

impl Selection {
    /// Returns to live when the selected session has been fully evicted.
    #[must_use]
    pub fn available<const N: usize>(self, archive: &Archive<N>, live: SessionId) -> Self {
        match self {
            Self::Historical(id)
                if id < live && archive.records().any(|record| record.session == id) =>
            {
                self
            }
            _ => Self::Live,
        }
    }

    /// Cycle from live through older retained sessions, then back to live.
    #[must_use]
    pub fn next<const N: usize>(self, archive: &Archive<N>, live: SessionId) -> Self {
        let before = match self.available(archive, live) {
            Self::Live => live,
            Self::Historical(id) => id,
        };
        archive
            .records()
            .rev()
            .find(|record| record.session < before)
            .map_or(Self::Live, |record| Self::Historical(record.session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Instant, Observation};

    fn stored(session: u32, elapsed: u64) -> StoredSample {
        StoredSample {
            session: SessionId::new(session).expect("nonzero session"),
            sample: Sample {
                at: Instant(elapsed),
                observation: Observation::Missing,
            },
        }
    }

    #[test]
    fn retention_and_navigation_span_sessions() -> Result<(), HistoryError> {
        let mut archive = Archive::<4>::new();
        let first = stored(1, 10);
        let second = stored(3, 0);
        let third = stored(5, 0);
        for item in [first, second, stored(3, 20), third] {
            archive.record(item)?;
        }
        assert_eq!(archive.next_session()?.get(), 6);
        let live = third.session;
        let selected = Selection::Live.next(&archive, live);
        assert_eq!(selected, Selection::Historical(second.session));
        assert_eq!(
            selected.next(&archive, live),
            Selection::Historical(first.session)
        );
        archive.record(stored(5, 10))?;
        assert_eq!(
            Selection::Historical(first.session).available(&archive, live),
            Selection::Live
        );
        assert_eq!(selected.next(&archive, live), Selection::Live);
        let monitor = archive
            .monitor::<1>(second.session, NonZeroU64::MIN)
            .expect("capacity one");
        assert!(monitor.history().copied().eq([stored(3, 20).sample]));
        assert!(
            archive
                .records()
                .copied()
                .eq([second, stored(3, 20), third, stored(5, 10)])
        );
        Ok(())
    }

    #[test]
    fn rejects_out_of_order_without_eviction_and_checks_id_overflow() -> Result<(), HistoryError> {
        let mut archive = Archive::<1>::new();
        let last = stored(u32::MAX, 10);
        archive.record(last)?;
        for invalid in [last, stored(u32::MAX, 9), stored(1, 100)] {
            assert_eq!(archive.record(invalid), Err(HistoryError::OutOfOrder));
        }
        assert!(archive.records().copied().eq([last]));
        assert_eq!(archive.next_session(), Err(HistoryError::SessionOverflow));
        Ok(())
    }
}
