//! Five complete mip chains in TreeMap order. Mesh seeds share the bank,
//! but a different UV atlas or swapped species must fail before upload.
use super::{ALPHA_CUTOFF, TreeMap};
use crate::{Error, model::CookedTree};
pub mod branch;
pub mod facets;
pub mod volume;

/// STW2 keeps every shoot contiguous in LOD 2. The last two atlas
/// columns on the bottom rows are reserved for its LOD 3 silhouette.
pub const GENERATOR_VERSION: u32 = 8;
pub const OAK_BLADES: usize = 12;
pub const SHRUB_BLADES: usize = 8;
pub const TIP_COLUMN: usize = 2;

pub fn layers(bytes: &[u8]) -> Result<[&[u8]; 5], Error> {
    if bytes.len()
        != TreeMap::ALL
            .into_iter()
            .map(TreeMap::mip_bytes)
            .sum::<usize>()
    {
        return Err(Error::Invalid("woodland material length"));
    }
    let mut offset = 0;
    Ok(TreeMap::ALL.map(|m| {
        let from = offset;
        offset += m.mip_bytes();
        &bytes[from..offset]
    }))
}

pub fn check(tree: &CookedTree, bytes: &[u8]) -> Result<(), Error> {
    let maps = layers(bytes)?;
    if tree.parts.len() != 2 {
        return Err(Error::Invalid("expected bark and sprays"));
    }
    for (p, (map, mask)) in tree.parts.iter().zip([
        (TreeMap::Bark, None),
        (TreeMap::Twigs, Some(ALPHA_CUTOFF as f32)),
    ]) {
        let s = &p.surface;
        if s.extent != [map.side() as u32; 2]
            || s.factor != [1.; 4]
            || s.cutoff != mask
            || !maps[map as usize].starts_with(&s.rgba)
        {
            return Err(Error::Invalid("woodland atlas does not match the tree"));
        }
    }
    Ok(())
}
