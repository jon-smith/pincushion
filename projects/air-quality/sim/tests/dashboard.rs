use air_quality_core::{Co2, Instant, Measurement, Monitor, Observation, Reading, Sample, display};
use pincushion_display::Frame;
use std::num::NonZeroU64;

#[cfg(test)]
fn dashboard(events: &[(u64, Option<u16>)], now: u64) -> Frame {
    let mut monitor = Monitor::<8>::new(NonZeroU64::new(3600).expect("positive interval"))
        .expect("nonempty history");
    for &(at, value) in events {
        let observation = value.map_or(Observation::Missing, |ppm| {
            Observation::Reading(Reading {
                co2: Measurement::Valid(Co2::from_ppm(ppm).expect("positive CO2")),
                temperature: Measurement::Missing,
                humidity: Measurement::Invalid,
            })
        });
        monitor
            .record(Sample {
                at: Instant(at),
                observation,
            })
            .expect("ordered readings");
    }
    let mut frame = Frame::new(display::SIZE).expect("frame should fit in memory");
    display::render(&monitor, Instant(now), &mut frame).expect("frame drawing is infallible");
    frame
}

fn ink(frame: &Frame, x: usize, y: usize) -> bool {
    frame.rows().nth(y).and_then(|row| row.get(x)) == Some(&0)
}

#[test]
fn explicit_and_elapsed_gaps_break_flat_traces() {
    let normal = Some(700);
    let continuous = dashboard(&[(0, normal), (3600, normal), (7200, normal)], 7200);
    let missing = dashboard(&[(0, normal), (3600, None), (7200, normal)], 7200);
    let delayed = dashboard(&[(0, normal), (7200, normal)], 7200);
    assert!(ink(&continuous, 372, 200));
    for frame in [&missing, &delayed] {
        assert!(!ink(frame, 372, 200));
        assert!(ink(frame, 385, 200));
    }
}

#[test]
fn spike_rescales_chart_and_stale_status_changes_header() {
    let events = [(0, Some(400)), (3600, Some(u16::MAX)), (7200, Some(400))];
    let fresh = dashboard(&events, 7200);
    assert!(ink(&fresh, 372, 149));
    let stale = dashboard(&events, 10800);
    assert!(!fresh.rows().take(30).eq(stale.rows().take(30)));
    let empty = dashboard(&[], 0);
    assert!(empty.rows().skip(194).take(13).any(|row| row.contains(&0)));
    assert!(
        empty
            .rows()
            .skip(135)
            .eq(dashboard(&events, 93600).rows().skip(135))
    );
}

#[test]
fn grayscale_adds_two_intermediate_shades_without_changing_monochrome() {
    let monitor = Monitor::<1>::new(NonZeroU64::MIN).expect("one history slot is valid");
    let mut gray = Frame::four_levels(display::SIZE).expect("frame should fit in memory");
    display::render(&monitor, Instant(0), &mut gray).expect("frame drawing is infallible");
    let levels = gray
        .rows()
        .flatten()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(levels, [0, 85, 170, 255].into());
    assert!(
        dashboard(&[], 0)
            .rows()
            .flatten()
            .all(|&v| v == 0 || v == 255)
    );
}

#[test]
fn historical_dashboard_labels_session_and_ends_at_its_last_sample() {
    use air_quality_core::history::{Archive, SessionId, StoredSample};

    let id = SessionId::FIRST;
    let mut archive = Archive::<3>::new();
    for (at, ppm) in [(0, 600), (3600, 900)] {
        archive
            .record(StoredSample {
                session: id,
                sample: Sample {
                    at: Instant(at),
                    observation: Observation::Reading(Reading {
                        co2: Measurement::Valid(Co2::from_ppm(ppm).expect("positive CO2")),
                        temperature: Measurement::Missing,
                        humidity: Measurement::Invalid,
                    }),
                },
            })
            .expect("ordered sample");
    }
    let monitor = archive
        .monitor::<8>(id, NonZeroU64::new(3600).expect("positive interval"))
        .expect("positive capacity");
    let mut historical = Frame::new(display::SIZE).expect("frame fits");
    display::render_historical(&monitor, id, &mut historical).expect("infallible drawing");
    let live = dashboard(&[(0, Some(600)), (3600, Some(900))], 3600);
    assert!(
        historical
            .rows()
            .skip(135)
            .take(135)
            .eq(live.rows().skip(135).take(135))
    );
    assert!(!historical.rows().take(30).eq(live.rows().take(30)));
    assert!(!historical.rows().skip(275).eq(live.rows().skip(275)));
}
