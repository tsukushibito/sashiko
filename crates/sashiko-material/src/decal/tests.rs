use super::*;
use crate::{Material, MaterialGraph};

fn image() -> Vec<Texel> {
    vec![Texel::new([1., 0., 0.], 1., [0.; 2], 0.6, 0.); 16 * 16]
}

#[test]
fn shared_cells_keep_order_and_the_whole_oriented_box() -> Result<()> {
    let wide = Projector {
        center: [-1., 0., 1.],
        size: [0.4, 3.6],
        normal: [0., 0., 1.],
        right: [0., 1., 0.],
        half_depth: 0.2,
        ..Default::default()
    };
    let over = Projector {
        size: [0.2; 2],
        sequence: 42,
        ..wide
    };
    let words = pack::directory(&[wide, over], 1., 1)?;
    assert_eq!(words[0] as i32, -3);
    assert_eq!(words[1], 0);
    assert_eq!(words[3], 4 | 2 << 16);
    for row in words[HEADER..HEADER + 8].as_chunks::<4>().0 {
        assert_eq!(
            row.iter().map(|x| x >> 24).collect::<Vec<_>>(),
            [1, 2, 2, 1]
        );
        let start = (row[1] & 0xffffff) as usize;
        let [a, b] = [words[start] as usize, words[start + 1] as usize];
        assert_eq!(words[a + 11] & 65535, 0);
        assert_eq!(words[b + 11] & 65535, 42);
    }
    Ok(())
}

#[test]
fn masked_mips_keep_colour_normal_and_tile_boundaries() -> Result<()> {
    let mut tile = image();
    let ink = tile[0];
    tile[1..].fill(Texel::new([0., 1., 1.], 0., [1., 0.], 0., 1.));
    let atlas = Atlas::pack(16, &[tile, image()], &[Projector::default()], 1.)?;
    let [w, h] = atlas.extent.map(|x| x as usize);
    let n = w * h * 4;
    assert_eq!(atlas.levels, 3);
    assert_eq!(atlas.pixels.len(), n + n / 4 + n / 16);
    let first = n + 4 * 8 * (w / 2);
    assert_eq!(atlas.pixels[first..first + 4], [255, 0, 0, 64]);
    assert_eq!(atlas.pixels[first + 32..first + 36], ink.surface);
    assert_eq!(atlas.pixels[first + 64..first + 68], ink.color);
    Ok(())
}

#[test]
fn mip_reduction_averages_linear_light_and_empty_normals_are_flat() {
    let black = Texel::new([0.; 3], 1., [0.; 2], 1., 0.);
    let white = Texel::new([1.; 3], 1., [0.; 2], 1., 0.);
    let half = Texel::reduce([black, black, white, white]);
    assert_eq!(half.color, [180, 180, 180, 255]);
    let empty = Texel::new([1.; 3], 0., [1., 0.], 0., 1.);
    assert_eq!(Texel::reduce([empty; 4]).surface, [128, 128, 255, 0]);
}

#[test]
fn atlas_can_widen_to_accommodate_the_directory() {
    let [w, h, rows] = pack::layout(1024, 16, 100).unwrap();
    assert!(w <= LIMIT && h <= LIMIT && rows == 1);
    assert!(pack::layout(1024, 29, 100).is_none());
}

#[test]
fn preparation_rejects_invalid_or_unbounded_data() {
    let d = Projector::default();
    for bad in [
        Projector {
            normal: d.right,
            ..d
        },
        Projector {
            size: [0., 1.],
            ..d
        },
        Projector {
            half_depth: f32::NAN,
            ..d
        },
        Projector { tile: 1, ..d },
        Projector { opacity: 1.1, ..d },
        Projector { receivers: 0, ..d },
        Projector {
            center: [f32::INFINITY; 3],
            ..d
        },
        Projector {
            size: [1e5; 2],
            ..d
        },
    ] {
        assert!(Atlas::pack(16, &[image()], &[bad], 1.).is_err());
    }
    assert!(Atlas::pack(16, &[image()], &[d; MAX_PER_CELL + 1], 2.).is_err());
}

#[test]
fn animated_mask_is_shading_only() -> Result<()> {
    let g = MaterialGraph::from(Material::dielectric());
    let base = g.compile()?;
    let projected = g.clone().layer(Layer::decals());
    let t = MaterialGraph::from_json(&projected.to_json()?)?.compile()?;
    assert_eq!(t.coverage_key(), base.coverage_key());
    assert_ne!(t.shader_key(), base.shader_key());
    assert_eq!(t.maps().len(), 1);
    assert_eq!(t.normal_uv_set(), None);
    let mut instance = t.instantiate();
    instance.set(Scope::Instance, SEQUENCE, &[14.25, 28., 0.5])?;
    assert!(instance.set(Scope::Instance, RECEIVER, &[0.]).is_err());
    assert!(
        instance
            .set(Scope::Instance, SEQUENCE, &[0., 1., f32::NAN])
            .is_err()
    );
    Ok(())
}

#[test]
fn clear_coat_or_bsdf_mix_belongs_above_a_projection() -> Result<()> {
    let g = MaterialGraph::from(Material::dielectric());
    let stamped = g.clone().layer(Layer::decals());
    stamped
        .clone()
        .layer(Layer::Coat(Default::default()))
        .compile()?;
    stamped.mix(Material::dielectric(), 0.5).compile()?;
    for bad in [
        g.clone().layer(Layer::Coat(Default::default())),
        g.clone().layer(Layer::MicroVisibility {
            texture: crate::texture("cavity"),
        }),
        g.mix(Material::dielectric(), 0.5),
    ] {
        assert!(bad.layer(Layer::decals()).compile().is_err());
    }
    Ok(())
}

#[test]
fn a_full_cell_and_the_last_number_do_not_wrap() -> Result<()> {
    let last = Projector {
        sequence: u16::MAX,
        receivers: 0x80,
        ..Default::default()
    };
    let words = pack::directory(&[last; MAX_PER_CELL], 1., 1)?;
    let entry = words[HEADER];
    assert_eq!((entry >> 24) as usize, MAX_PER_CELL);
    let slot = (entry & 0xffffff) as usize + MAX_PER_CELL - 1;
    let address = words[slot] as usize;
    assert_eq!(words[address + 3] & 255, 0x80);
    assert_eq!(words[address + 11] & 65535, u16::MAX as u32);
    Ok(())
}
