use super::*;
use crate::terrain::atlas::AtlasLayout;

#[test]
fn a_wall_in_front_blocks_the_entire_volume_on_all_four_axes() {
    let grid = AtlasLayout::new([-4; 2], 8).unwrap().grid();
    let n = grid.dimensions()[0];
    let tree = Crown {
        radius: 0.4,
        top: 1.,
    };
    for forward in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let mut bed = vec![0.; n * n];
        let right = forward.cross(Vec3::Y);
        for (i, y) in bed.iter_mut().enumerate() {
            let [x, z] = grid.world([i % n, i / n]);
            if Vec3::new(x, 0., z).dot(forward) == 120. {
                *y = 12.;
            }
        }
        let mut view = Ridge::default();
        let eye = Vec3::new(0.31, 2.5, -0.57);
        view.build(grid, &bed, eye, forward);
        let bound = |d: f32, h: f32| view.hides(forward * d - eye, h, tree);
        assert!(!bound(90., 5.)); // wall behind the tree
        assert!(!bound(121., 11.)); // front of the tree can reach the wall
        assert!(bound(184., 13.)); // entire crown behind the ridge
        assert!(!bound(184., 18.)); // an exposed tip is enough
        assert!(!view.hides(forward * 92. + right * 184. - eye, 4., tree));
        view.update(None, eye, forward, [1920, 1080]);
        assert!(!view.hides(forward * 184. - eye, 13., tree));
    }
}

#[test]
fn a_gap_in_one_bin_or_a_low_horizon_never_culls_the_tip() {
    let grid = AtlasLayout::new([-4; 2], 8).unwrap().grid();
    let n = grid.dimensions()[0];
    let tree = Crown {
        radius: 0.5,
        top: 1.,
    };
    let target = Vec3::new(0., -30., 194.);
    let eye = Vec3::Y * 30.;
    let mut bed = vec![0.; n * n];
    let ridge = 32 + 128 / 8;
    let line = &mut bed[n * ridge..n * (ridge + 1)];
    line.fill(20.);
    let mut view = Ridge::default();
    view.build(grid, &bed, eye, Vec3::Z);
    assert!(view.hides(target, 11., tree));
    assert!(!view.hides(target, 16., tree));
    // The top of a broad crown spans multiple slope bins.
    let broad = Crown { radius: 1., ..tree };
    bed[n * ridge + 33] = 0.;
    let mut view = Ridge::default();
    view.build(grid, &bed, eye, Vec3::Z);
    assert!(!view.hides(target, 11., broad));
    assert!(view.hides(target + Vec3::X * 63., 11., broad));
}

#[test]
fn hidden_crowns_have_no_sight_line_past_broken_ground() {
    // Independent reference: trace rays to points along the upper rim
    // against piecewise linear terrain sections, without any bins.
    let grid = AtlasLayout::new([-4; 2], 8).unwrap().grid();
    let n = grid.dimensions()[0];
    let eye = Vec3::new(1.74, 8., -3.152);
    let mut count = 0;
    for forward in [Vec3::X, -Vec3::Z] {
        let side = forward.cross(Vec3::Y);
        let bed: Vec<_> = (0..n * n)
            .map(|i| {
                let [x, z] = grid.world([i % n, i / n]);
                let delta = Vec3::new(x, 0., z) - eye;
                let along = delta.dot(forward);
                let lateral = delta.dot(side);
                let hill = (18. - (along - 88. - 0.28 * lateral).abs() * 0.63).max(0.);
                hill * (0.76 + 0.24 * (lateral * 0.12).cos())
            })
            .collect();
        let mut ridge = Ridge::default();
        ridge.build(grid, &bed, eye, forward);
        for depth in [90., 128., 156., 197.] {
            for k in -46..47 {
                let offset = k as f32 * 3.781;
                for height in [6., 13., 16., 24.] {
                    let root = forward * depth + side * offset - Vec3::Y * eye.y();
                    let crown = Crown {
                        radius: 0.39,
                        top: 1.,
                    };
                    if !ridge.hides(root, height, crown) {
                        continue;
                    }
                    count += 1;
                    for step in 0..20 {
                        let (s, c) = (step as f32 * std::f32::consts::TAU / 20.).sin_cos();
                        let target = root
                            + Vec3::Y * height
                            + (side * s + forward * c) * (height * crown.radius);
                        let axis = usize::from(forward.z() != 0.);
                        let mut crossed = false;
                        for i in 0..n {
                            let plane = grid.world([i, i])[axis];
                            let t =
                                (plane - [eye.x(), eye.z()][axis]) / [target.x(), target.z()][axis];
                            if !(0. ..1.).contains(&t) {
                                continue;
                            }
                            let pos = eye + target * t;
                            let v = grid.lattice([pos.x(), pos.z()])[1 - axis];
                            let j = v.floor() as usize;
                            let at = |j| bed[if axis == 1 { i * n + j } else { j * n + i }];
                            if pos.y() < at(j) + (at(j + 1) - at(j)) * v.fract() {
                                crossed = true;
                                break;
                            }
                        }
                        assert!(crossed, "unblocked rim at {target:?}");
                    }
                }
            }
        }
    }
    assert!(count > 100);
}
