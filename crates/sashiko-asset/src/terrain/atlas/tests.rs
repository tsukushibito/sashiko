use super::*;

fn tile(n: usize, fine: bool) -> Vec<u8> {
    let mut data = Vec::with_capacity(n * n * BYTES);
    for z in 0..n {
        for x in 0..n {
            // The height at each overview vertex is zero. X and Z are
            // periodic so the same bytes can be used in every sector.
            let bump = if fine {
                (x % 16 + z % 16) as f32 * 0.01
            } else {
                0.
            };
            for v in [bump, 1., 0.5, 0.5] {
                data.extend(v.to_le_bytes());
            }
            data.extend([0, 255, 0, 0]);
            data.extend([0; 12]);
        }
    }
    data
}
fn fixture() -> TerrainAtlas {
    let layout = AtlasLayout::new([-2; 2], 4).unwrap();
    let fallback = tile(33, false);
    let near = tile(129, true);
    let index = AtlasIndex {
        version: ATLAS_VERSION,
        layout,
        overview: BlobRef::of(&fallback),
        pages: vec![BlobRef::of(&near); 16],
        sites: None,
        rocks: None,
    };
    let store = ObjectStore::with_reader(".", move |_, n| {
        Ok(if n == near.len() as u64 {
            near.clone()
        } else {
            fallback.clone()
        })
    });
    index.load(store).unwrap()
}

#[test]
fn bounded_reader_hands_stale_sectors_back_after_a_turn_and_closes_full() {
    let a = fixture();
    assert!(AtlasStream::new(a.clone(), [0.; 2], 2, 0).is_err());
    assert!(AtlasStream::new(a.clone(), [0.; 2], 2, 5).is_err());
    let mut s = AtlasStream::new(a.clone(), [-110.; 2], 2, 3).unwrap();
    assert!(s.poll().unwrap().is_none());
    assert_eq!(s.pending(), 3);
    for p in [[110.; 2], [-110., 110.], [-110.; 2]] {
        assert!(s.move_to(p));
        let start = std::time::Instant::now();
        while !s.window().ready() {
            if let Some(u) = s.poll().unwrap() {
                assert_ne!(u.status, Arrival::Invalid);
                assert!(u.transferred > 0);
                s.advance(51);
            }
            assert!(s.pending() <= 3 && start.elapsed().as_secs() < 20);
            std::thread::yield_now();
        }
        assert_eq!(s.pending(), 0);
        assert!(s.window().snapshot().is_ok());
        assert_eq!(s.window().geology().unwrap(), None);
    }
    assert_eq!(s.window().stats().discarded, 3);
    assert_eq!(s.window().stats().published, 12);
    // Shutdown without waiting for an in-flight batch.
    assert!(s.move_to([110.; 2]));
    s.poll().unwrap();
    assert_eq!(s.pending(), 3);
}

#[test]
fn capacity_bad_page_cancel_retry_and_teleport_keep_the_parent_visible() {
    let atlas = fixture();
    assert!(AtlasWindow::new(atlas.clone(), [0., 0.], 7).is_err());
    assert!(AtlasWindow::new(atlas.clone(), [0., 0.], 0).is_err());
    assert!(atlas.read([0, 4]).is_err());
    let mut w = AtlasWindow::new(atlas.clone(), [-100.; 2], 2).unwrap();
    assert!(!w.move_to([f32::NAN, 0.]));
    let t = w.request().unwrap();
    assert_eq!(t.id(), [0; 2]);
    assert_eq!(w.vertex(t.id(), [1, 1]), Some(0.));
    assert!(w.fail(t));
    assert!(w.retry(t.id()));
    let b = w.request().unwrap();
    assert_ne!(b, t);
    assert!(!w.cancel(t));
    assert_eq!(w.complete(t, atlas.read(t.id()).unwrap()).0, Arrival::Stale);
    assert_eq!(
        w.complete(b, atlas.read([1, 0]).unwrap()).0,
        Arrival::Invalid
    );
    assert!(w.retry(b.id()));
    let c = w.request().unwrap();
    assert!(w.move_to([120., 120.]));
    assert_eq!(w.complete(c, atlas.read(c.id()).unwrap()).0, Arrival::Stale);
    assert!(w.snapshot().is_err());
    assert_eq!(w.stats().discarded, 2);
    assert_eq!(w.stats().failed, 2);
    assert_eq!(w.resident_bytes(), 0);
    for f in [[120., 120.], [-120., -120.], [0., 0.], [128., 128.]] {
        assert!(w.move_to(f));
        while let Some(t) = w.request() {
            let p = atlas.read(t.id()).unwrap();
            assert_eq!(w.complete(t, p).0, Arrival::Published);
        }
        assert!(w.ready());
        assert_eq!(w.snapshot().unwrap().grid(), w.grid());
    }
    assert_eq!(
        w.resident_bytes(),
        4 * 129 * 129 * std::mem::size_of::<TerrainSample>()
    );
    assert_eq!(
        w.stats().peak_bytes,
        5 * 129 * 129 * std::mem::size_of::<TerrainSample>()
    );
}

#[test]
fn shared_vertices_follow_the_coarser_neighbour_during_blend() {
    let atlas = fixture();
    let mut w = AtlasWindow::new(atlas.clone(), [-110.; 2], 2).unwrap();
    let first = w.request().unwrap();
    assert_eq!(
        w.complete(first, atlas.read(first.id()).unwrap()).0,
        Arrival::Published
    );
    w.advance(255);
    assert_eq!(w.vertex([0, 0], [1, 1]), Some(0.02));
    assert_eq!(w.vertex([0, 0], [128, 1]), Some(0.));
    let next = w.request().unwrap();
    assert_eq!(next.id(), [1, 0]);
    assert_eq!(
        w.complete(next, atlas.read(next.id()).unwrap()).0,
        Arrival::Published
    );
    for _ in 0..16 {
        for z in 0..=128 {
            assert_eq!(w.vertex([0, 0], [128, z]), w.vertex([1, 0], [0, z]));
        }
        w.advance(20);
    }
    assert_eq!(w.vertex([0, 0], [128, 1]), Some(0.01));
    assert!(w.move_to([10., -110.]));
    assert_eq!(w.vertex([1, 0], [0, 1]), Some(0.));
}

#[test]
fn a_page_from_another_atlas_never_replaces_a_live_slot() {
    let mut w = AtlasWindow::new(fixture(), [0., 0.], 3).unwrap();
    let t = w.request().unwrap();
    let p = fixture().read(t.id()).unwrap();
    assert_eq!(w.complete(t, p).0, Arrival::Invalid);
    assert_eq!(w.stats().published, 0);
    assert_eq!(w.get(t.id()).map(|p| p.bytes()), None);
    assert!(!w.ready());
}
