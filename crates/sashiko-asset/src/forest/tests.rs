use super::*;

const DOMAIN: Domain = Domain {
    origin: [-128.; 2],
    side: 256.,
};

fn prototype() -> Prototype {
    Prototype {
        center: [0., 5., 0.],
        size: [4., 10.],
        digest: Digest::of(b"tree"),
    }
}

#[test]
fn stand_members_are_exact_even_when_representatives_recur_at_multiple_scales() -> io::Result<()> {
    let rev = Digest::of(b"forest");
    let mut source = trees();
    source[0].authored = true;
    let bytes = DOMAIN.cook(rev, &[prototype()], &source, None)?.bytes;
    let mut archive = Archive::from_bytes(bytes, rev)?;
    let mut root_members = Vec::new();
    let mut visited = 0;
    archive.visit_stands(DOMAIN, |stand, leaves| {
        assert_eq!(stand.members as usize, leaves.len());
        assert!(leaves.contains(&source[stand.id as usize]));
        if leaves.len() == 256 {
            root_members.extend_from_slice(leaves);
        }
        visited += 1;
        Ok(())
    })?;
    assert!(visited > 16);
    root_members.sort_by_key(|t| t.id);
    assert_eq!(root_members, source);
    assert!(
        archive
            .visit_stands(
                Domain {
                    side: 32.,
                    ..DOMAIN
                },
                |_, _| Ok(())
            )
            .is_err()
    );
    Ok(())
}

fn trees() -> Vec<Instance> {
    (0..4096)
        .map(|i| Instance {
            id: i,
            root: [(i % 64) as f32 * 4. - 126., 0., (i / 64) as f32 * 4. - 126.],
            scale: [1.; 3],
            members: 1,
            ..Default::default()
        })
        .collect()
}

#[test]
fn hierarchy_is_a_partition_and_local_edits_only_rebuild_ancestors() -> io::Result<()> {
    let r = Digest::of(b"one");
    let mut input = trees();
    let first = DOMAIN.cook(r, &[prototype()], &input, None)?;
    input.reverse();
    let mut archive = Archive::from_bytes(first.bytes.clone(), r)?;
    let clean = DOMAIN.cook(r, &[prototype()], &input, Some(&mut archive))?;
    assert_eq!(clean.rebuilt, 0);
    assert_eq!(first.bytes, clean.bytes);
    let mut page = vec![];
    let mut data = vec![];
    for i in 0..=archive.root() {
        archive.load(i, &mut data, &mut page)?;
        let node = &archive.nodes()[i];
        assert_eq!(node.population, page.iter().map(|t| t.members).sum::<u32>());
        if node.is_leaf() {
            assert!(page.iter().all(|t| t.members == 1));
        }
    }
    assert!(page.len() <= 64);
    assert!(page.iter().all(|t| t.scale[0] > 1. && t.scale[1] == 1.));
    input[0].root[1] = 1.;
    let next = Digest::of(b"two");
    let local = DOMAIN.cook(next, &[prototype()], &input, Some(&mut archive))?;
    assert_eq!(local.rebuilt, 4);
    assert_eq!(
        local.bytes,
        DOMAIN.cook(next, &[prototype()], &input, None)?.bytes
    );
    assert!(Archive::from_bytes(local.bytes, r).is_err());
    let other = Prototype {
        digest: next,
        ..prototype()
    };
    assert_eq!(
        DOMAIN.cook(r, &[other], &input, Some(&mut archive))?.reused,
        0
    );
    Ok(())
}

#[test]
fn isolated_ridge_trees_stay_separate_above_the_grove() -> io::Result<()> {
    let r = Digest::of(b"ridge");
    let mut input = trees()[..8].to_vec();
    for (i, t) in input.iter_mut().enumerate() {
        t.root = [i as f32 + 2., i as f32, 2.];
    }
    for (i, x) in [-120., -100., -75.].into_iter().enumerate() {
        input.push(Instance {
            id: 8 + i as u64,
            root: [x, 70., -100.],
            ..input[0]
        });
    }
    let mut archive = Archive::from_bytes(DOMAIN.cook(r, &[prototype()], &input, None)?.bytes, r)?;
    let mut page = vec![];
    archive.load(archive.root(), &mut vec![], &mut page)?;
    assert_eq!(page.len(), 4);
    assert!(input[8..].iter().all(|tree| page.contains(tree)));
    let stand = page.iter().find(|t| t.members == 8).unwrap();
    let (center, [_, h]) = stand.crown(prototype());
    assert_eq!(center[1] + h / 2., 17.);
    assert_eq!(center[1] - h / 2., 0.);
    Ok(())
}

#[test]
fn corrupted_child_is_lazy_and_repaired_by_the_next_cook() -> io::Result<()> {
    let r = Digest::of(b"forest");
    let input = trees();
    let correct = DOMAIN.cook(r, &[prototype()], &input, None)?.bytes;
    let mut bytes = correct.clone();
    let offset = 40 + u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    bytes[offset] ^= 1;
    let mut archive = Archive::from_bytes(bytes, r)?;
    let mut page = vec![];
    let mut data = vec![];
    archive.load(archive.root(), &mut data, &mut page)?;
    assert!(archive.load(0, &mut data, &mut page).is_err());
    let fixed = DOMAIN.cook(r, &[prototype()], &input, Some(&mut archive))?;
    assert_eq!(fixed.rebuilt, 1);
    assert_eq!(fixed.bytes, correct);
    Ok(())
}

#[test]
fn empty_forests_and_namespaced_placements() -> io::Result<()> {
    let r = Digest::of(&[]);
    let bytes = DOMAIN.cook(r, &[], &[], None)?.bytes;
    assert_eq!(Archive::from_bytes(bytes, r)?.nodes().len(), 1);
    let t = trees()[0];
    assert!(DOMAIN.cook(r, &[prototype()], &[t, t], None).is_err());
    let authored = Instance {
        authored: true,
        ..t
    };
    assert!(DOMAIN.cook(r, &[prototype()], &[t, authored], None).is_ok());
    assert!(
        DOMAIN
            .cook(r, &[prototype()], &[Instance { yaw: f32::NAN, ..t }], None)
            .is_err()
    );
    Ok(())
}
