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

fn run(directory: &Path, days: &str, export: &[&str]) -> io::Result<()> {
    let output = Command::new(env!("CARGO_BIN_EXE_air-quality-sim"))
        .current_dir(directory)
        .args(["--store", "history.bin"])
        .arg(days)
        .args(export)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(())
}

fn check_dashboard(directory: &Path, filename: &str) -> io::Result<()> {
    let png = fs::read(directory.join("simulator-output").join(filename))?;
    // PNG signature followed by the IHDR length, type, width and height.
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x01\x90\0\0\x01\x2c"));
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

    run(&directory.0, "1", &["--png"])?;
    check_dashboard(&directory.0, "air-quality.png")?;
    let first = read_snapshot(&path)?;
    run(&directory.0, "1", &["--png", "--gray"])?;
    check_dashboard(&directory.0, "air-quality-gray.png")?;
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
    assert!(restored.iter().any(|record| record.session.get() == 2
        && record.sample.at == Instant(44100)
        && matches!(record.sample.observation, Observation::Reading(_))));

    run(&directory.0, "5", &[])?;
    let retained = read_snapshot(&path)?;
    assert!(
        retained
            .iter()
            .map(|record| (record.session.get(), record.sample.at.0))
            .eq((288..1440).map(|sample| (3, sample * 300)))
    );
    Ok(())
}
