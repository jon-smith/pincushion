//! Host snapshot adapter. The caller must ensure a single writer per path.
use air_quality_core::{
    history::Archive,
    persistence::{
        HEADER_SIZE, RECORD_SIZE, decode_header, decode_record, encode_header, encode_record,
    },
};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

fn invalid(error: impl std::fmt::Debug) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{error:?}"))
}

fn read_archive<const N: usize>(mut reader: impl Read) -> io::Result<Archive<N>> {
    let mut header = [0; HEADER_SIZE];
    reader.read_exact(&mut header)?;
    let count = usize::try_from(decode_header(header).map_err(invalid)?).map_err(invalid)?;
    if count > N {
        return Err(invalid("history exceeds configured capacity"));
    }
    let mut archive = Archive::new();
    for _ in 0..count {
        let mut bytes = [0; RECORD_SIZE];
        reader.read_exact(&mut bytes)?;
        archive
            .record(decode_record(bytes).map_err(invalid)?)
            .map_err(invalid)?;
    }
    if reader.read(&mut [0; 1])? != 0 {
        return Err(invalid("unexpected trailing history data"));
    }
    Ok(archive)
}

fn write_archive<const N: usize>(mut writer: impl Write, archive: &Archive<N>) -> io::Result<()> {
    let count = u32::try_from(archive.records().len()).map_err(invalid)?;
    writer.write_all(&encode_header(count))?;
    for &stored in archive.records() {
        writer.write_all(&encode_record(stored))?;
    }
    writer.flush()
}

/// Missing files start empty. Invalid or unreadable files are never silently replaced.
pub fn load<const N: usize>(path: &Path) -> io::Result<Archive<N>> {
    match File::open(path) {
        Ok(file) => read_archive(BufReader::new(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Archive::new()),
        Err(error) => Err(error),
    }
}

fn create_temporary(path: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let name = path
        .file_name()
        .ok_or_else(|| invalid("missing history filename"))?;
    for _ in 0..8 {
        let mut temporary_name = name.to_os_string();
        temporary_name.push(format!(
            ".tmp.{}.{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let temporary = path.with_file_name(temporary_name);
        match File::create_new(&temporary) {
            Ok(file) => return Ok((temporary, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "history temporary file collisions",
    ))
}

fn replace_snapshot(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let (temporary, mut file) = create_temporary(path)?;
    let result = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Writes a complete snapshot to a sibling temporary file before atomic replacement.
/// Does not guarantee durability across machine power loss.
pub fn save<const N: usize>(path: &Path, archive: &Archive<N>) -> io::Result<()> {
    replace_snapshot(path, |file| write_archive(BufWriter::new(file), archive))
}

#[cfg(test)]
mod tests {
    use super::*;
    use air_quality_core::{
        Instant, Observation, Sample,
        history::{SessionId, StoredSample},
    };
    use std::{
        io::Cursor,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "pincushion-history-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn stored(session: u32, at: u64) -> StoredSample {
        StoredSample {
            session: SessionId::new(session).expect("nonzero session"),
            sample: Sample {
                at: Instant(at),
                observation: Observation::Missing,
            },
        }
    }

    #[test]
    fn snapshot_survives_restart_and_failed_replacement() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let path = directory.0.join("history.bin");
        let mut archive = load::<3>(&path)?;
        archive.record(stored(1, 100)).expect("ordered sample");
        save(&path, &archive)?;
        let mut restored = load::<3>(&path)?;
        assert_eq!(restored.next_session().expect("next session").get(), 2);
        restored.record(stored(2, 0)).expect("elapsed restarts");
        let result = replace_snapshot(&path, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("injected write failure"))
        });
        assert!(result.is_err());
        assert!(load::<3>(&path)?.records().copied().eq([stored(1, 100)]));
        assert_eq!(fs::read_dir(&directory.0)?.count(), 1);
        save(&path, &restored)?;
        assert!(load::<3>(&path)?.records().eq(restored.records()));
        Ok(())
    }

    #[test]
    fn rejects_every_truncation_and_trailing_data() -> io::Result<()> {
        let mut archive = Archive::<2>::new();
        archive.record(stored(1, 0)).expect("first sample");
        archive.record(stored(2, 0)).expect("next session");
        let mut bytes = Vec::new();
        write_archive(&mut bytes, &archive)?;
        for limit in 0..bytes.len() {
            assert!(
                read_archive::<2>(Cursor::new(&bytes).take(u64::try_from(limit).map_err(invalid)?))
                    .is_err()
            );
        }
        assert!(read_archive::<1>(bytes.as_slice()).is_err());
        bytes.push(0);
        assert!(read_archive::<2>(bytes.as_slice()).is_err());
        Ok(())
    }

    #[test]
    fn rejects_invalid_order_and_unsupported_version_without_overwriting() -> io::Result<()> {
        let directory = TestDirectory::new()?;
        let path = directory.0.join("history.bin");
        let mut bytes = encode_header(2).to_vec();
        bytes.extend(encode_record(stored(1, 10)));
        bytes.extend(encode_record(stored(1, 0)));
        fs::write(&path, &bytes)?;
        assert!(load::<2>(&path).is_err());
        assert_eq!(fs::read(&path)?, bytes);
        fs::write(&path, b"PAQH\x02\0\0\0\0")?;
        assert!(load::<2>(&path).is_err());
        assert_eq!(fs::read(&path)?, b"PAQH\x02\0\0\0\0");
        Ok(())
    }
}
