use air_quality_core::{
    Instant, Observation, SensorError,
    history::StoredSample,
    persistence::{HEADER_SIZE, RECORD_SIZE, decode_header, decode_record},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

struct TestDirectory(PathBuf);

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(path: &Path, days: &str) -> io::Result<()> {
    let output = Command::new(env!("CARGO_BIN_EXE_air-quality-sim"))
        .arg("--store")
        .arg(path)
        .arg(days)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(())
}

fn read_snapshot(path: &Path) -> io::Result<Vec<StoredSample>> {
    let bytes = fs::read(path)?;
    let (header, payload) = bytes
        .split_first_chunk::<HEADER_SIZE>()
        .ok_or_else(|| io::Error::other("missing header"))?;
    let count = decode_header(*header).map_err(|error| io::Error::other(format!("{error:?}")))?;
    let (records, trailing) = payload.as_chunks::<RECORD_SIZE>();
    assert_eq!(trailing, []);
    assert_eq!(records.len(), count as usize);
    records
        .iter()
        .map(|record| {
            decode_record(*record).map_err(|error| io::Error::other(format!("{error:?}")))
        })
        .collect()
}

#[test]
fn independent_processes_restore_sessions_and_bound_retention() -> io::Result<()> {
    let directory =
        std::env::temp_dir().join(format!("pincushion-cli-history-{}", std::process::id()));
    fs::create_dir(&directory)?;
    let directory = TestDirectory(directory);
    let path = directory.0.join("history.bin");

    run(&path, "1")?;
    let first = read_snapshot(&path)?;
    run(&path, "1")?;
    let restored = read_snapshot(&path)?;
    assert!(restored.iter().take(288).eq(first.iter()));
    assert!(
        restored
            .iter()
            .map(|record| (record.session.get(), record.sample.at.0))
            .eq((1..=2).flat_map(|session| (0..288).map(move |sample| (session, sample * 300))))
    );
    assert!(restored.iter().any(|record| record.session.get() == 2
        && record.sample.at == Instant(43200)
        && record.sample.observation == Observation::Missing));
    assert!(restored.iter().any(|record| record.session.get() == 2
        && record.sample.at == Instant(43500)
        && record.sample.observation == Observation::Fault(SensorError::Communication)));

    run(&path, "5")?;
    let retained = read_snapshot(&path)?;
    assert!(
        retained
            .iter()
            .map(|record| (record.session.get(), record.sample.at.0))
            .eq((288..1440).map(|sample| (3, sample * 300)))
    );
    Ok(())
}
