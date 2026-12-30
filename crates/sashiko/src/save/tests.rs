use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Debug, Default, Deserialize, Serialize)]
struct Score(u32);

impl SaveData for Score {
    const VERSION: u32 = 1;

    fn migrate(version: u32, data: serde_json::Value) -> io::Result<Self> {
        assert_eq!(version, 0);
        Ok(Self(serde_json::from_value(data["points"].clone())?))
    }

    fn validate(&self) -> io::Result<()> {
        if self.0 > 100 {
            return Err(io::Error::other("score out of range"));
        }
        Ok(())
    }
}

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "sashiko-save-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn slot(&self) -> SaveSlot {
        SaveSlot::new(&self.0)
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn missing_then_saved_and_interrupted_replacement() {
    let dir = Directory::new();
    let slot = dir.slot();
    assert!(slot.read_optional::<Score>().unwrap().is_none());
    slot.update(|s: &mut Score| s.0 = 7).unwrap();
    assert_eq!(slot.read_optional::<Score>().unwrap().unwrap().0, 7);
    fs::write(dir.0.join("pending.json"), b"interrupted").unwrap();
    assert_eq!(slot.read::<Score>().unwrap().0, 7);
}

#[test]
fn reads_legacy_files_and_validates_after_migration() {
    let dir = Directory::new();
    let file = dir.0.join("data.json");
    fs::write(&file, br#"{"version":1,"data":42}"#).unwrap();
    assert_eq!(dir.slot().read::<Score>().unwrap().0, 42);
    fs::write(&file, br#"{"version":0,"data":{"points":3}}"#).unwrap();
    assert_eq!(dir.slot().read::<Score>().unwrap().0, 3);
    fs::write(&file, br#"{"version":0,"data":{"points":101}}"#).unwrap();
    assert_eq!(
        dir.slot().read::<Score>().unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn update_preserves_future_and_corrupt_records() {
    let dir = Directory::new();
    let file = dir.0.join("data.json");
    let original = encode(&Score(42)).unwrap();
    let tampered = original.replacen("42", "43", 1);
    for bad in [
        r#"{"version":2,"data":99}"#,
        r#"{"version":1,"data":42,"crc32":null}"#,
        "{",
        &tampered,
        &original.replace("crc32", "crc33"),
    ] {
        fs::write(&file, bad).unwrap();
        let err = dir
            .slot()
            .update(|_: &mut Score| panic!("must not edit"))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read_to_string(&file).unwrap(), bad);
    }
}

#[test]
fn simultaneous_writers_preserve_updates() {
    let dir = Directory::new();
    let room = Arc::new(Barrier::new(4));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let slot = dir.slot();
            let room = Arc::clone(&room);
            scope.spawn(move || {
                room.wait();
                slot.update(|count: &mut Score| count.0 += 1).unwrap();
            });
        }
    });
    assert_eq!(dir.slot().read::<Score>().unwrap().0, 4);
}

#[test]
fn submissions_do_not_wait_for_a_locked_slot_and_close_drains_the_latest() {
    let dir = Directory::new();
    let mut writer = dir.slot().writer().unwrap();
    dir.slot()
        .update(|s: &mut Score| {
            s.0 = 1;
            for value in 2..=100 {
                writer.submit(Score(value)).unwrap();
            }
        })
        .unwrap();
    writer.close().unwrap();
    assert_eq!(dir.slot().read::<Score>().unwrap().0, 100);
}

#[test]
fn failed_snapshot_preserves_previous_record_and_reports_error_on_close() {
    let dir = Directory::new();
    dir.slot().update(|s: &mut Score| s.0 = 3).unwrap();
    let mut writer = dir.slot().writer().unwrap();
    writer.submit(Score(101)).unwrap();
    assert!(writer.close().is_err());
    assert_eq!(dir.slot().read::<Score>().unwrap().0, 3);
}

#[test]
fn unwritable_slot_reports_background_failure() {
    let dir = Directory::new();
    let file = dir.0.join("file");
    fs::write(&file, b"occupied").unwrap();
    let mut writer = SaveSlot::new(file).writer().unwrap();
    writer.submit(Score(1)).unwrap();
    let start = std::time::Instant::now();
    while writer.take_error().is_none() {
        assert!(start.elapsed().as_secs() < 5, "no write error reported");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    writer.close().unwrap();
}
