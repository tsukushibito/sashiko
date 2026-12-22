use super::*;
#[cfg(test)]
mod tests;

// Geology byte followed by fourteen f32 lanes, all little endian.
// Keep this order independent of Rust padding and enum discriminants.
const SITE: usize = 57;
pub(super) const MAX_MESH: u64 = 8 + 12 * (65_536 + 131_072);
pub(in crate::terrain) fn site_bytes(grid: TerrainGrid) -> u64 {
    (grid.cells() as u64 + 1).pow(2) * SITE as u64
}

#[cfg(feature = "world-encode")]
pub fn encode_sites(sites: &[BedrockSample]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(sites.len() * SITE);
    for s in sites {
        bytes.push(match s.geology {
            Geology::Granite => 0,
            Geology::Sandstone => 1,
            Geology::Alluvium => 2,
        });
        for value in [
            s.exposure,
            s.joint_azimuth_rad,
            s.joint_spacing_m,
            s.weathering,
            s.eroded_m,
            s.deposited_m,
            s.slope_rad,
            s.curvature,
            s.catchment_m2,
            s.wetness,
            s.earthwork_m,
            s.road,
            s.bank,
            s.protection,
        ] {
            bytes.extend(value.to_le_bytes());
        }
    }
    bytes
}

pub(in crate::terrain) fn decode_sites(
    grid: TerrainGrid,
    bytes: &[u8],
) -> io::Result<Arc<[BedrockSample]>> {
    if bytes.len() as u64 != site_bytes(grid) {
        return Err(invalid("bad bedrock span"));
    }
    let mut samples = Vec::with_capacity(bytes.len() / SITE);
    for record in bytes.as_chunks::<SITE>().0 {
        let geology = match record[0] {
            0 => Geology::Granite,
            1 => Geology::Sandstone,
            2 => Geology::Alluvium,
            _ => return Err(invalid("unknown geology")),
        };
        let lanes = record[1..].as_chunks::<4>().0;
        let f = |i: usize| f32::from_le_bytes(lanes[i]);
        let value = BedrockSample {
            geology,
            exposure: f(0),
            joint_azimuth_rad: f(1),
            joint_spacing_m: f(2),
            weathering: f(3),
            eroded_m: f(4),
            deposited_m: f(5),
            slope_rad: f(6),
            curvature: f(7),
            catchment_m2: f(8),
            wetness: f(9),
            earthwork_m: f(10),
            road: f(11),
            bank: f(12),
            protection: f(13),
        };
        if !value.valid() {
            return Err(invalid("invalid stratum"));
        }
        samples.push(value);
    }
    Ok(samples.into())
}

#[cfg(feature = "world-encode")]
pub fn encode_mesh(mesh: &RockMesh) -> io::Result<Vec<u8>> {
    mesh.validate().map_err(invalid)?;
    let mut bytes = Vec::with_capacity(8 + 12 * (mesh.positions.len() + mesh.triangles.len()));
    for n in [mesh.positions.len(), mesh.triangles.len()] {
        bytes.extend((n as u32).to_le_bytes());
    }
    for p in &mesh.positions {
        for v in p.to_array() {
            bytes.extend(v.to_le_bytes());
        }
    }
    for &face in &mesh.triangles {
        for v in face {
            bytes.extend(v.to_le_bytes());
        }
    }
    Ok(bytes)
}

pub(super) fn decode_mesh(bytes: &[u8]) -> io::Result<RockMesh> {
    if bytes.len() < 8 {
        return Err(invalid("truncated rock header"));
    }
    let n = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
    let m = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if !(3..=65_536).contains(&n) || !(1..=131_072).contains(&m) || bytes.len() != 8 + 12 * (n + m)
    {
        return Err(invalid("invalid rock page length"));
    }
    let lanes = bytes[8..].as_chunks::<4>().0.as_chunks::<3>().0;
    let mesh = RockMesh {
        positions: lanes[..n]
            .iter()
            .map(|v| v.map(f32::from_le_bytes).into())
            .collect(),
        triangles: lanes[n..]
            .iter()
            .map(|v| v.map(u32::from_le_bytes))
            .collect(),
    };
    mesh.validate().map_err(invalid)?;
    Ok(mesh)
}
