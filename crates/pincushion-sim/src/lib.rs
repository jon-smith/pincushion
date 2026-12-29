//! Deterministic host simulation with a virtual clock and scripted input changes.

use std::time::Duration;

#[derive(Debug, Eq, PartialEq)]
pub enum ScenarioError {
    ZeroStep,
    UnorderedChanges,
}

/// Starts at zero and yields ticks strictly before `end`.
///
/// Supply a positive step and strictly increasing change times. Each input
/// remains active until replaced. At each tick the latest change at or before
/// that tick wins, so short pulses between ticks can be missed. The iterator
/// can be cloned or cycled without copying the inputs.
pub fn scenario<'a, T>(
    step: Duration,
    end: Duration,
    initial: &'a T,
    changes: &'a [(Duration, T)],
) -> Result<impl Iterator<Item = (Duration, &'a T)> + Clone, ScenarioError> {
    if step.is_zero() {
        return Err(ScenarioError::ZeroStep);
    }
    if !changes.iter().map(|(at, _)| at).is_sorted_by(|a, b| a < b) {
        return Err(ScenarioError::UnorderedChanges);
    }
    let mut pending = changes.iter().peekable();
    let mut current = initial;
    let clock = std::iter::successors(Some(Duration::ZERO), move |now| now.checked_add(step));
    Ok(clock.take_while(move |now| *now < end).map(move |now| {
        while let Some((_, input)) = pending.next_if(|(at, _)| *at <= now) {
            current = input;
        }
        (now, current)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_change_wins_even_at_tick_boundaries() {
        let ms = Duration::from_millis;
        let changes = [(ms(0), 1), (ms(3), 2), (ms(10), 3), (ms(20), 4)];
        let ticks = scenario(ms(10), ms(20), &0, &changes).expect("ordered changes should run");
        assert!(ticks.eq([(ms(0), &1), (ms(10), &3)]));
    }

    #[test]
    fn rejects_ambiguous_timing() {
        let second = Duration::from_secs(1);
        assert!(matches!(
            scenario(Duration::ZERO, second, &(), &[]),
            Err(ScenarioError::ZeroStep)
        ));
        for at in [Duration::ZERO, second] {
            assert!(matches!(
                scenario(second, second, &(), &[(second, ()), (at, ())]),
                Err(ScenarioError::UnorderedChanges)
            ));
        }
    }
}
