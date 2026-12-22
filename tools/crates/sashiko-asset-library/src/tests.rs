use super::*;
use serde_json::json;

#[test]
fn detect_damage_and_stale_project_edits() {
    let path = std::env::temp_dir().join(format!(
        "sashiko-library-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(path.join("images")).unwrap();
    let hash = format!("{:x}", Sha256::digest(b"bark"));
    let original = path.join("images").join(&hash);
    fs::write(&original, b"bark").unwrap();
    fs::write(
        path.join("library.json"),
        json!({"version":2,"materials":{"oak":{
            "id":"oak","kind":"tree","version":1,"design":{"size":1},"images":{"bark":hash}
        }}})
        .to_string(),
    )
    .unwrap();
    let library = Library::open(&path).unwrap();
    let oak = library.get("oak").unwrap();
    assert_eq!(library.image(oak, "bark").unwrap(), b"bark");
    fs::write(original, b"broken").unwrap();
    assert!(library.image(oak, "bark").is_err());
    let mut first = DesignEdit::open(&path, "oak").unwrap();
    let mut stale = DesignEdit::open(&path, "oak").unwrap();
    first.save(json!({"size":2})).unwrap();
    assert!(stale.save(json!({"size":3})).is_err());
    assert_eq!(
        Library::open(&path).unwrap().get("oak").unwrap().design,
        Some(json!({"size":2}))
    );
    first.save(json!({"size":1})).unwrap();
    assert_eq!(first.version(), 3);
    assert!(
        DesignEdit::from_library(&library, "oak")
            .unwrap()
            .save(json!({"size":4}))
            .is_err()
    );
    fs::remove_dir_all(path).unwrap();
}

#[test]
fn stale_sibling_aborts_the_whole_save_and_preserves_guards() -> io::Result<()> {
    let path = std::env::temp_dir().join(format!("sashiko-pair-{}", std::process::id()));
    fs::create_dir_all(&path)?;
    let file = path.join("library.json");
    fs::write(
        &file,
        json!({"version":2,"materials":{
            "a":{"id":"a","kind":"grass-stand","version":1,"images":{},"design":{"size":1}},
            "b":{"id":"b","kind":"grass-stand","version":1,"images":{},"design":{"size":1}}
        }})
        .to_string(),
    )?;
    let mut a = DesignEdit::open(&path, "a")?;
    let mut b = DesignEdit::open(&path, "b")?;
    DesignEdit::open(&path, "b")?.save(json!({"size":2}))?;
    let before = fs::read(&file)?;
    let save = |a: &mut DesignEdit, b: &mut DesignEdit| {
        DesignEdit::save_batch([(a, json!({"size":3})), (b, json!({"size":4}))])
    };
    assert!(save(&mut a, &mut b).is_err());
    assert_eq!(before, fs::read(&file)?);
    assert_eq!((a.version(), b.version()), (1, 1));
    b = DesignEdit::open(&path, "b")?;
    save(&mut a, &mut b)?;
    assert_eq!((a.version(), b.version()), (2, 3));
    fs::remove_dir_all(path)
}
