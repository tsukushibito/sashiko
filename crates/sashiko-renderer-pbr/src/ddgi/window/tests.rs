use super::*;
use crate::ddgi::{DdgiVolume, layout::FRAME_BYTES, tracking};

#[test]
fn first_publication_can_visit_both_grids_before_the_camera_moves() -> Result<()> {
    let volume = DdgiVolume::new([-8., -2., -15.], [28., 13., 24.], [12, 5, 12])?;
    let camera = DdgiCamera {
        previous: [-252., -4., 407.],
        current: [-252., -4., 407.],
    };
    for (near, far, batches) in [
        (80, Some((4, 80)), 17),
        (240, Some((2, 91)), 15),
        (720, None, 1),
    ] {
        let layout = DdgiTracking::new(volume, near, far, true)?.with_rough_reflections();
        let sweep = WindowProbeSchedule::sweep(layout)?;
        assert_eq!(WindowProbeSchedule::progressive(layout).initial_batches, 1);
        assert_eq!(sweep.initial_batches, batches);
        let mut data = vec![[0; 4]; layout.frame_bytes() as usize / 4];
        let mut seen = vec![false; layout.probes() as usize];
        for i in 0..batches {
            assert!(!seen.iter().all(|v| *v));
            tracking::schedule(layout, camera, u32::from(i), i == 0, &mut data)?;
            for (v, &word) in seen.iter_mut().zip(&data[FRAME_BYTES / 4..]) {
                *v |= u32::from_le_bytes(word) & 0x7fff_ffff != 0;
            }
        }
        assert!(seen.iter().all(|v| *v));
    }
    Ok(())
}

#[test]
fn an_oversized_sweep_is_rejected_before_preparation() -> Result<()> {
    let volume = DdgiVolume::new([-8.; 3], [8.; 3], [8, 4, 8])?;
    let layout = DdgiTracking::new(volume, 1, None, true)?;
    assert!(WindowProbeSchedule::sweep(layout).is_err());
    Ok(())
}
