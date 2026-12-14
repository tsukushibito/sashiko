//! Project adapter for the procedural base and the shared authored layers.
use super::{Layout, MAX_PLACEMENTS, layout};
use sashiko::asset::{
    Digest,
    world::{Grid, Layers, Limits},
};
use std::{io, path::Path};

pub fn grid() -> Grid {
    Grid {
        world: "echoes-of-the-valley".into(),
        base: 1,
        origin: [-250, -250],
        dimensions: [5, 5],
        region_m: 100,
        step_m: 2,
    }
}

pub const LIMITS: Limits = Limits {
    samples: layout::BUDGET,
    placements: MAX_PLACEMENTS,
};

pub fn open(root: &Path) -> io::Result<(Digest, Layout)> {
    let (revision, layers) = Layers::open(root, &grid(), LIMITS)?;
    Ok((revision, Layout::from_layers(&layers)?))
}

#[cfg(feature = "review-cli")]
pub fn bake(source: &sashiko::asset::world::WorldSource) -> io::Result<Layers> {
    struct ValleyFields(Layout);
    impl sashiko::asset::world::biome::EnvironmentProvider for ValleyFields {
        fn elevation(&self, [x, z]: [f32; 2]) -> f32 {
            self.0.height(x, z)
        }
        fn field(&self, key: &str, [x, z]: [f32; 2]) -> io::Result<f32> {
            match key {
                "trail_distance" => {
                    Ok((x.abs() + z - 194.).abs() * std::f32::consts::FRAC_1_SQRT_2)
                }
                _ => Err(io::Error::other(format!(
                    "unknown valley environment field {key}"
                ))),
            }
        }
    }
    let mut layers = source.layers.clone();
    if let Some(biomes) = &source.biomes {
        let fields = ValleyFields(Layout::from_layers(&layers)?);
        layers.biomes = Some(std::sync::Arc::new(biomes.bake(&grid(), &fields)?));
    }
    Ok(layers)
}

#[cfg(feature = "review-cli")]
pub(crate) fn positions(layers: &Layers) -> io::Result<Vec<[f32; 3]>> {
    let layout = Layout::from_layers(layers)?;
    Ok(layout
        .items()
        .iter()
        .map(|&item| {
            let p = layout.position(item);
            [p.x(), p.y(), p.z()]
        })
        .collect())
}

#[cfg(feature = "review")]
pub fn snapshot(root: &Path) -> io::Result<(Digest, Layout, Layers)> {
    let (revision, layers) = Layers::open(root, &grid(), LIMITS)?;
    Ok((revision, Layout::from_layers(&layers)?, layers))
}

#[cfg(feature = "review-cli")]
pub fn edit(
    base: &Layers,
    operations: &[sashiko::authoring::world::Operation],
) -> io::Result<Layers> {
    Layout::from_layers(base)?;
    let result = sashiko::authoring::world::apply(base, operations, Layout::edit_terrain)
        .map_err(io::Error::other)?;
    Layout::from_layers(&result)?;
    Ok(result)
}

#[cfg(all(test, feature = "review-cli"))]
mod tests {
    use super::*;
    use crate::valley::{Valley, at};
    use sashiko::{
        asset::world::Placement, authoring::world::Operation, math::Vec3, physics::Bodies,
    };

    fn command(s: &str) -> Operation {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn moving_by_id_across_a_seam_moves_only_the_manual_collider() {
        let layers = edit(&Layers::default(), &[
            command(r#"{"op":"sculpt","stroke":{"center":[50,190],"radius":9,"strength":1,"brush":"lower"}}"#),
            command(r#"{"op":"add","item":{"id":"marker","kind":"boulder","x":46,"z":190,"turn":1,"scale":3}}"#),
        ]).unwrap();
        let moved = edit(
            &layers,
            &[command(r#"{"op":"move","id":"marker","x":54,"z":190}"#)],
        )
        .unwrap();
        assert_eq!(moved.placements.len(), 1);
        assert_eq!(moved.placements[0].id, "marker");
        assert_eq!(moved.terrain, layers.terrain);
        assert_eq!(
            moved.terrain.iter().filter(|(p, _)| *p == [25, 95]).count(),
            1
        );
        let mut valley = Valley::new();
        let settle = |v: &mut Valley, p| {
            let start = std::time::Instant::now();
            while !v.ready(p) {
                v.update(p, 0);
                assert!(start.elapsed().as_secs() < 8);
                std::thread::yield_now();
            }
        };
        let check = |v: &Valley, rock: Option<i16>| {
            for x in [46, 54] {
                let xf = f32::from(x);
                let floor = v.layout().height(xf, 190.);
                // Probe the interior of a floor triangle, not a shared vertex.
                let origin = Vec3::new(xf + 0.17, floor + 4., 190.33);
                let top = v
                    .physics
                    .ray(origin, -Vec3::Y * 8., Bodies::Fixed)
                    .unwrap()
                    .point
                    .y();
                let expected = if rock == Some(x) {
                    floor + 1.77
                } else {
                    v.layout().height(origin.x(), origin.z())
                };
                assert!((top - expected).abs() < 0.005, "{x} {expected} {top}");
            }
        };
        valley
            .set_layout(Layout::from_layers(&layers).unwrap())
            .unwrap();
        settle(&mut valley, at([50., 190.]));
        check(&valley, Some(46));
        valley
            .set_layout(Layout::from_layers(&moved).unwrap())
            .unwrap();
        check(&valley, Some(54));
        settle(&mut valley, at([-160., -160.]));
        settle(&mut valley, at([50., 190.]));
        check(&valley, Some(54));
        let removed = edit(&moved, &[command(r#"{"op":"remove","id":"marker"}"#)]).unwrap();
        valley
            .set_layout(Layout::from_layers(&removed).unwrap())
            .unwrap();
        check(&valley, None);
    }

    #[test]
    fn invalid_batches_never_install_a_prefix() {
        let base = Layers::default();
        let rock = || {
            command(
                r#"{"op":"add","item":{"id":"marker","kind":"boulder","x":46,"z":190,"turn":0,"scale":1}}"#,
            )
        };
        for bad in [
            rock(),
            command(r#"{"op":"remove","id":"generated"}"#),
            command(r#"{"op":"move","id":"marker","x":0,"z":0}"#),
            command(
                r#"{"op":"sculpt","stroke":{"center":[0,-180],"radius":2,"strength":1,"brush":"lower"}}"#,
            ),
        ] {
            assert!(edit(&base, &[rock(), bad]).is_err());
            assert_eq!(base, Layers::default());
        }
        let too_many: Vec<_> = (0..=MAX_PLACEMENTS)
            .map(|i| Operation::Add {
                item: Placement {
                    id: format!("b{i}"),
                    kind: "bush".into(),
                    x: 3 * i as i16,
                    z: 115,
                    turn: 0,
                    scale: 1,
                },
            })
            .collect();
        assert!(edit(&base, &too_many).is_err());
        assert!(edit(&base, &too_many[..MAX_PLACEMENTS]).is_ok());
    }
}
