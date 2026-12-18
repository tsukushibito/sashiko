//! Adapt the scan's existing position/normal/UV streams and chart-preserving
//! levels. The original glTF also references maps the game does not ship.
use crate::Result;
use sashiko_vegetation_cook::{
    Mesh, Vec3, Vertex,
    cook::{Part, Surface, TreeSource, cook_tree},
};
use std::{fs, path::Path, sync::Arc};

fn mesh(path: &Path) -> Result<Arc<Mesh>> {
    let bytes = fs::read(path)?;
    let (header, rest) = bytes.split_at_checked(8).ok_or("short scan header")?;
    let count = u32::from_le_bytes(header[..4].try_into()?) as usize;
    let n = u32::from_le_bytes(header[4..].try_into()?) as usize;
    if !(1..=30000).contains(&n) || count > rest.len() / 32 || rest.len() != count * 32 + n * 4 {
        return Err("invalid scan dimensions".into());
    }
    let (data, indices) = rest.split_at(count * 32);
    let vertices = data
        .as_chunks::<32>()
        .0
        .iter()
        .map(|row| {
            let [x, y, z, nx, ny, nz, u, v] =
                std::array::from_fn(|i| f32::from_le_bytes(row.as_chunks::<4>().0[i]));
            let normal = Vec3::new(nx, ny, nz).normalize_or_zero();
            let axis = if normal.y().abs() < 0.95 {
                Vec3::Y
            } else {
                Vec3::X
            };
            let [a, b, c] = axis.cross(normal).normalize_or_zero().to_array();
            Vertex {
                position: Vec3::new(x, y, z),
                normal,
                tangent: [a, b, c, 1.],
                uv: [u, v],
                wind: [0.; 2],
            }
        })
        .collect();
    let indices = indices
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w))
        .collect();
    Ok(Arc::new(Mesh { vertices, indices }))
}

fn part(out: &Path, name: &str) -> Result<Part> {
    let texture = fs::read(out.join(format!("{name}.rgba")))?;
    let (header, data) = texture.split_at_checked(12).ok_or("short image header")?;
    let extent = std::array::from_fn(|i| u32::from_le_bytes(header.as_chunks::<4>().0[i]));
    if extent.iter().any(|n| !(1..=8192).contains(n)) {
        return Err("scan image extent".into());
    }
    let size = (extent[0] * extent[1] * 4) as usize;
    let surface = Surface {
        extent,
        rgba: data.get(..size).ok_or("truncated scan image")?.into(),
        factor: [1.; 4],
        cutoff: None,
    };
    let level = |i| mesh(&out.join(format!("quiver-{i}-{name}.mesh")));
    Ok(Part {
        levels: [level(0)?, level(1)?, level(2)?],
        surface,
    })
}

pub(super) fn valley(out: &Path) -> Result<()> {
    let scan = cook_tree(TreeSource::Levels(vec![
        part(out, "trunk")?,
        part(out, "crown")?,
    ]))?;
    fs::write(out.join("quiver.canopy"), scan.canopy.encode())?;
    Ok(())
}
