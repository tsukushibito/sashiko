//! All five geometric levels select strips from a common local skeleton.
//! Only the projected ground footprint remains at level 5.
use super::blade::{Axis, Collar, Part};
use super::interaction::GrassResponse;
use crate::Vec3;
use std::io::{self, Write};

pub const SIDE: usize = 2048;
pub const MAP_BYTES: usize = 2048 * 2048 + 1024 * 1024 + 512 * 512 + 256 * 256 + 128 * 128;
pub const FAR: usize = 64;
const AXIS_BYTES: usize = 115;
const STRIP_BYTES: usize = 10;
const TAG: &[u8; 8] = b"SASGRS06";
pub const DIVISIONS: [usize; 5] = [4, 2, 2, 1, 1];
pub(super) const MAX_STAND_SIDE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub side: usize,
    pub flex: f32,
    pub response: [GrassResponse; 2],
    pub ends: [f32; 5],
    pub fade: [f32; 5],
}
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid grass prototype")
}
impl Profile {
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(TAG)?;
        out.write_all(&(self.side as u32).to_le_bytes())?;
        for value in [self.flex]
            .into_iter()
            .chain(self.ends)
            .chain(self.fade)
            .chain(self.response.into_iter().flat_map(|r| r.0))
        {
            out.write_all(&value.to_le_bytes())?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Strip {
    pub axis: u32,
    pub width: f32,
    pub grid: (usize, usize),
}
impl Strip {
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        out.write_all(&self.axis.to_le_bytes())?;
        out.write_all(&self.width.to_le_bytes())?;
        out.write_all(&[self.grid.0 as u8, self.grid.1 as u8])?;
        Ok(())
    }
}
impl Axis {
    pub fn write(self, out: &mut impl Write) -> io::Result<()> {
        let part = match self.part {
            Part::Culm => 0,
            Part::Leaf => 1,
            Part::Stem => 2,
            Part::Silk => 3,
        };
        out.write_all(&[part, self.tile])?;
        for n in [self.seed, self.plant] {
            out.write_all(&n.to_le_bytes())?;
        }
        for n in self
            .curve
            .into_iter()
            .chain([self.side, self.root, self.origin])
            .flat_map(|v| v.to_array())
            .chain([
                self.width,
                self.fold,
                self.twist,
                self.stiffness,
                self.ambient,
                self.damage,
            ])
        {
            out.write_all(&n.to_le_bytes())?;
        }
        // The blades follow their sheath in descending ring order.
        out.write_all(&[self.collar.map_or(0, Collar::code)])
    }
    fn read(src: &mut &[u8], previous: &[Axis]) -> io::Result<Self> {
        let part = match take(src, 1)?[0] {
            0 => Part::Culm,
            1 => Part::Leaf,
            2 => Part::Stem,
            3 => Part::Silk,
            _ => return Err(bad()),
        };
        let tile = take(src, 1)?[0];
        let seed = u64::from_le_bytes(take(src, 8)?.try_into().unwrap());
        let plant = u64::from_le_bytes(take(src, 8)?.try_into().unwrap());
        let mut a = [0.; 24];
        for f in &mut a {
            *f = f32::from_bits(word(src)? as u32);
            if !(-32.0..=32.).contains(f) {
                return Err(bad());
            }
        }
        if tile >= 16
            || a[18] <= 0.
            || a[18] > 1.
            || a[21..].iter().any(|f| !(0.0..=1.).contains(f))
        {
            return Err(bad());
        }
        let v = |i: usize| Vec3::new(a[i], a[i + 1], a[i + 2]);
        let code = take(src, 1)?[0];
        let collar = if code == 0 {
            if part == Part::Leaf {
                return Err(bad());
            }
            None
        } else {
            let ring = code / 6;
            let count = if tile >= 8 { 11 } else { 5 };
            if part != Part::Leaf || !(1..=count).contains(&ring) {
                return Err(bad());
            }
            let index = previous
                .len()
                .checked_sub(usize::from(count + 1 - ring))
                .ok_or_else(bad)?;
            let stem = &previous[index];
            if !stem.sheath()
                || stem.tile / 8 != tile / 8
                || stem.plant != plant
                || stem.root != v(12)
                || stem.origin != v(15)
                || stem.stiffness != a[21]
            {
                return Err(bad());
            }
            Some(Collar {
                tip: stem.curve[2],
                diameter: stem.width,
                ring,
                sector: code % 6,
            })
        };
        Ok(Self {
            curve: [v(0), v(3), v(6)],
            side: v(9),
            root: v(12),
            origin: v(15),
            width: a[18],
            fold: a[19],
            twist: a[20],
            stiffness: a[21],
            ambient: a[22],
            damage: a[23],
            collar,
            part,
            tile,
            seed,
            plant,
        })
    }
}
pub struct Cell {
    pub strips: Vec<Strip>,
}
pub struct Prototype<'a> {
    pub profile: Profile,
    pub axes: Vec<Axis>,
    pub footprint: &'a [[u8; 4]],
    pub images: [[u8; 32]; 3],
    pub lod: [Vec<Cell>; 5],
}
fn take<'a>(src: &mut &'a [u8], count: usize) -> io::Result<&'a [u8]> {
    let (part, rest) = src.split_at_checked(count).ok_or_else(bad)?;
    *src = rest;
    Ok(part)
}
fn word(src: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take(src, 4)?.try_into().unwrap()) as usize)
}
impl<'a> Prototype<'a> {
    pub fn read(mut src: &'a [u8]) -> io::Result<Self> {
        if take(&mut src, 8)? != TAG {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "incompatible grass asset, recook from the stand design",
            ));
        }
        let side = word(&mut src)?;
        let mut nums = [0.; 11];
        for v in &mut nums {
            *v = f32::from_bits(word(&mut src)? as u32);
        }
        let mut response = GrassResponse::presets();
        for r in &mut response {
            for v in &mut r.0 {
                *v = f32::from_bits(word(&mut src)? as u32);
            }
            if !r.valid() {
                return Err(bad());
            }
        }
        let profile = Profile {
            response,
            side,
            flex: nums[0],
            ends: nums[1..6].try_into().unwrap(),
            fade: nums[6..].try_into().unwrap(),
        };
        if !(1..=MAX_STAND_SIDE).contains(&side)
            || !(0.0..=1.).contains(&profile.flex)
            || !profile.ends.iter().all(|x| (0.1..=112.).contains(x))
            || !profile.ends.windows(2).all(|x| x[0] < x[1])
            || !profile.fade.iter().all(|x| (0.01..=0.5).contains(x))
        {
            return Err(bad());
        }
        let footprint = take(&mut src, FAR * FAR * 4)?.as_chunks::<4>().0;
        let mut images = [[0; 32]; 3];
        for map in &mut images {
            map.copy_from_slice(take(&mut src, 32)?);
        }
        let count = word(&mut src)?;
        if count == 0 || count > 875_000 || count > src.len() / AXIS_BYTES {
            return Err(bad());
        }
        let mut axes = Vec::with_capacity(count);
        for _ in 0..count {
            axes.push(Axis::read(&mut src, &axes)?);
        }
        let mut lod = std::array::from_fn(|_| Vec::new());
        for (level, (cells, n)) in lod.iter_mut().zip(DIVISIONS).enumerate() {
            let mut remaining = 3_500_000usize;
            for _ in 0..(side * n).pow(2) {
                let v = word(&mut src)?;
                if v > count || v > src.len() / STRIP_BYTES {
                    return Err(bad());
                }
                let mut strips = Vec::with_capacity(v);
                for _ in 0..v {
                    let axis = word(&mut src)?;
                    let width = f32::from_bits(word(&mut src)? as u32);
                    let shape = take(&mut src, 2)?;
                    let grid = (shape[0] as usize, shape[1] as usize);
                    if axis >= count || !(0.000001..=1.).contains(&width) {
                        return Err(bad());
                    }
                    // The shader can collapse excess rings of a template
                    // but cannot invent missing segments or cross sections.
                    let organ = axes[axis];
                    let ok = if level >= 3 {
                        matches!(organ.part, Part::Leaf | Part::Culm | Part::Silk)
                            && grid == (6 - level, 1)
                            && (0.002..=0.254).contains(&width)
                    } else if organ.sheath() {
                        (level == 0 && grid == (organ.rings(), 6))
                            || (matches!(level, 1 | 2) && organ.tile >= 8 && grid == (1, 2))
                    } else {
                        matches!(
                            (axes[axis].part, level, grid),
                            (Part::Leaf, 0, (3..=26, 2))
                                | (Part::Leaf, 1, (1..=9, 1))
                                | (Part::Leaf, 2, (1..=5, 1))
                                | (Part::Silk, _, (1..=3, 1))
                                | (Part::Culm | Part::Stem, 0, (1, 3))
                                | (Part::Culm, 1 | 2, (1, 2))
                        ) || matches!(
                            (organ.part, organ.tile, level, grid),
                            (Part::Silk, 14, 0, (4..=8, 1)) | (Part::Silk, 14, 1, (4..=5, 1))
                        )
                    };
                    if !ok {
                        return Err(bad());
                    }
                    remaining = remaining
                        .checked_sub((grid.0 + 1) * (grid.1 + 1))
                        .ok_or_else(bad)?;
                    strips.push(Strip {
                        axis: axis as u32,
                        width,
                        grid,
                    });
                }
                cells.push(Cell { strips });
            }
        }
        if !src.is_empty() {
            return Err(bad());
        }
        Ok(Self {
            profile,
            axes,
            footprint,
            images,
            lod,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Vec<u8>, usize, usize) {
        let mut out = Vec::new();
        Profile {
            side: 1,
            flex: 0.6,
            response: GrassResponse::presets(),
            ends: [1., 4., 12., 30., 60.],
            fade: [0.25; 5],
        }
        .write(&mut out)
        .unwrap();
        out.extend_from_slice(&[0; FAR * FAR * 4]);
        out.extend_from_slice(&[91; 96]);
        out.extend_from_slice(&2u32.to_le_bytes());
        let stem = Axis {
            part: Part::Stem,
            side: Vec3::X,
            curve: [Vec3::ZERO, Vec3::Y, Vec3::Y * 2.],
            width: 0.005,
            plant: 9,
            seed: 48,
            tile: 7,
            stiffness: 0.7,
            ambient: 0.4,
            damage: 0.05,
            collar: None,
            root: Vec3::ZERO,
            origin: Vec3::ZERO,
            fold: 0.45,
            twist: 1.,
        };
        stem.write(&mut out).unwrap();
        let offset = out.len();
        Axis {
            part: Part::Leaf,
            collar: Some(Collar {
                tip: stem.curve[2],
                diameter: stem.width,
                ring: 5,
                sector: 2,
            }),
            ..stem
        }
        .write(&mut out)
        .unwrap();
        assert_eq!(out.len() - offset, AXIS_BYTES);
        let strip = out.len() + 4;
        for (i, dim) in DIVISIONS.into_iter().enumerate() {
            for j in 0..dim * dim {
                let n = u32::from(j == 0) + u32::from(i == 0 && j == 0);
                out.extend_from_slice(&n.to_le_bytes());
                if n > 0 {
                    Strip {
                        axis: 1,
                        width: 0.005,
                        grid: [(8, 2), (4, 1), (2, 1), (3, 1), (2, 1)][i],
                    }
                    .write(&mut out)
                    .unwrap();
                }
                if n == 2 {
                    Strip {
                        axis: 0,
                        width: stem.width,
                        grid: (5, 6),
                    }
                    .write(&mut out)
                    .unwrap();
                }
            }
        }
        (out, offset, strip)
    }
    #[test]
    fn one_axis_supports_five_lods_and_three_external_maps() {
        let (mut out, axis, strip) = sample();
        let p = Prototype::read(&out).unwrap();
        assert_eq!(p.axes.len(), 2);
        assert_eq!(p.axes[1].collar.unwrap().sector, 2);
        assert_eq!(p.axes[0].seed, 48);
        assert_eq!(p.images, [[91; 32]; 3]);
        for (i, n) in [8, 4, 2, 3, 2].into_iter().enumerate() {
            assert_eq!(p.lod[i][0].strips[0].grid.0, n);
        }
        for (offset, wrong) in [
            (7, b'5'),
            (axis + AXIS_BYTES - 1, 6),
            (axis, 8),
            (axis + 1, 16),
            (strip, 2),
            (axis + AXIS_BYTES - 1, 0),
            (strip + 18, 1),
            (strip + 8, 27),
            (strip + 9, 3),
        ] {
            let saved = out[offset];
            out[offset] = wrong;
            assert!(Prototype::read(&out).is_err());
            out[offset] = saved;
        }
        out[axis + 18..axis + 22].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(Prototype::read(&out).is_err());
    }
    #[cfg(feature = "renderer")]
    #[test]
    fn atlas_uses_the_longest_strip_in_each_draw_bin() {
        let (bytes, _, _) = sample();
        let mut p = Prototype::read(&bytes).unwrap();
        let mut table = super::super::render::atlas::Table::stands();
        assert_eq!(table.add(0, &p).unwrap(), [8, 1, 1, 1, 5, 1, 4, 2, 3, 2]);
        // Put both longer and shorter strips in the last subcell. The
        // earlier subcell still determines the minimum usable length.
        let mut strip = p.lod[0][0].strips[0];
        for n in [17, 6, 10] {
            strip.grid.0 = n;
            p.lod[0].last_mut().unwrap().strips.push(strip);
        }
        assert!(table.add(1, &p).is_err());
        let parent = p.lod[0][0].strips[1];
        p.lod[0].last_mut().unwrap().strips.push(parent);
        assert_eq!(table.add(1, &p).unwrap(), [8, 17, 1, 1, 5, 1, 4, 2, 3, 2]);
    }

    #[cfg(feature = "renderer")]
    #[test]
    fn atlas_transitions_follow_the_axis_even_for_non_nested_levels() {
        let (bytes, _, _) = sample();
        let mut p = Prototype::read(&bytes).unwrap();
        // Remove L2, and use deliberately different adjacent widths.
        p.lod[1][0].strips[0].width = 0.000001;
        p.lod[2][0].strips.clear();
        p.lod[4][0].strips[0].width = 0.2539;
        let mut table = super::super::render::atlas::Table::stands();
        table.add(0, &p).unwrap();
        let image = table.finish().unwrap();
        let word = |row: usize, channel: usize| {
            let i = row * 16 + channel * 4;
            f32::from_le_bytes(image.bytes[i..i + 4].try_into().unwrap()) as u32
        };
        let base = word(0, 2) as usize;
        for (offset, current, finer, next, width) in [
            (0, 8, false, 4, 0.000001),
            (16, 4, true, 0, 0.),
            (24, 3, false, 2, 0.2539),
            (25, 2, true, 0, 0.),
        ] {
            let range = word(base + offset, 0) as usize;
            let first = word(range, 0) as usize;
            let bits = word(first, 1);
            assert!(bits < 1 << 24);
            assert_eq!(bits & 31, current);
            assert_eq!((bits >> 5) & 15, next);
            assert_eq!(bits & 512 != 0, finer);
            let decoded = f32::from_bits((bits >> 10) << 16);
            assert!((decoded - width).abs() <= width * 0.004);
        }
    }

    #[cfg(feature = "renderer")]
    #[test]
    fn light_samples_share_the_axis_and_range_words_without_changing_the_draws() {
        let (bytes, _, _) = sample();
        let mut stand = Prototype::read(&bytes).unwrap();
        let mut table = super::super::render::atlas::Table::stands();
        stand.profile.side = MAX_STAND_SIDE + 1;
        assert!(table.add(0, &stand).is_err());
        stand.profile.side = 1;
        // This elevated canopy shields the lower part of the original
        // shoot. Its light interception is independent of LOD selection.
        let upper = Axis {
            curve: [-0.4, 0., 0.4].map(|x| Vec3::new(x, 1., 0.)),
            width: 0.02,
            collar: None,
            ..stand.axes[1]
        };
        stand.axes.extend([upper; 100]);
        assert_eq!(
            table.add(0, &stand).unwrap(),
            [8, 1, 1, 1, 5, 1, 4, 2, 3, 2]
        );
        let image = table.finish().unwrap();
        let word = |row: usize, channel: usize| {
            let i = row * 16 + channel * 4;
            f32::from_le_bytes(image.bytes[i..i + 4].try_into().unwrap()) as usize
        };
        let base = word(0, 2);
        for offset in [16, 20, 24, 25] {
            let first = word(word(base + offset, 0), 0);
            let tag = word(word(first, 0), 3);
            assert_eq!(tag & 3, 1); // leaf
            assert_ne!((tag >> 2) & 7, 0); // shaded base
            assert_eq!(tag >> 5, 0); // exposed tip
            let ranges = word(base + offset, 1);
            assert_eq!(ranges & 15, 1);
            assert_eq!(ranges >> 4 > 0, offset >= 24);
            assert!(ranges >> 4 <= 7);
        }
    }

    #[cfg(feature = "renderer")]
    #[test]
    fn mixed_ranges_keep_cogon_when_turf_returns_to_the_ground() {
        let (bytes, _, _) = sample();
        let mut p = Prototype::read(&bytes).unwrap();
        // The cogon seed sorts after turf if species grouping is lost.
        let mut cogon = p.axes[1];
        cogon.tile = 8;
        cogon.seed += 1;
        p.axes.push(cogon);
        for cells in &mut p.lod[2..] {
            let strips = &mut cells[0].strips;
            strips.push(Strip {
                axis: 2,
                ..strips[0]
            });
        }
        let mut table = super::super::render::atlas::Table::stands();
        table.add(0, &p).unwrap();
        let image = table.finish().unwrap();
        let word = |row: usize, channel: usize| {
            let i = row * 16 + channel * 4;
            f32::from_le_bytes(image.bytes[i..i + 4].try_into().unwrap()) as usize
        };
        let base = word(0, 2);
        for offset in [20, 24, 25] {
            let range = word(base + offset, 0);
            assert_eq!((word(range, 1), word(range, 3)), (2, 1));
            let first = word(range, 0);
            assert_eq!(word(word(first, 0) + 3, 3), 8);
            assert_eq!(word(word(first + 1, 0) + 3, 3), 7);
        }
    }

    #[cfg(feature = "renderer")]
    #[test]
    fn distant_ranges_group_each_panicle_with_its_support_before_leaves() {
        let (bytes, _, _) = sample();
        let mut p = Prototype::read(&bytes).unwrap();
        let mut blade = p.axes[1];
        blade.tile = 8;
        blade.collar = None;
        // Include a leaf whose seed sorts in front of both flowering stems.
        for (part, plant) in [
            (Part::Leaf, 1),
            (Part::Culm, 13),
            (Part::Silk, 13),
            (Part::Culm, 7),
            (Part::Silk, 7),
        ] {
            p.axes.push(Axis {
                part,
                plant,
                seed: plant,
                ..blade
            });
        }
        for cells in &mut p.lod[3..] {
            let strips = &mut cells[0].strips;
            for axis in [2, 4, 6, 3, 5] {
                strips.push(Strip { axis, ..strips[0] });
            }
        }
        let mut table = super::super::render::atlas::Table::stands();
        table.add(0, &p).unwrap();
        let image = table.finish().unwrap();
        let word = |row: usize, channel: usize| {
            let i = row * 16 + channel * 4;
            f32::from_le_bytes(image.bytes[i..i + 4].try_into().unwrap()) as usize
        };
        for offset in [24, 25] {
            let range = word(word(0, 2) + offset, 0);
            let packed = word(range, 2);
            assert_eq!(packed & 15, offset - 16);
            assert_eq!(packed >> 4, 2);
            assert_eq!((word(range, 1), word(range, 3)), (6, 5));
            let first = word(range, 0);
            let axis = |i| word(first + i, 0);
            let stride = axis(1) - axis(0);
            assert!(stride > 0);
            assert_eq!(axis(3) - axis(2), stride);
            assert_eq!(axis(0), axis(2) + 2 * stride);
            assert_eq!(axis(2), axis(4) + stride);
            assert_eq!(axis(4), axis(5) + stride);
        }
    }

    #[test]
    fn reaction_header_is_checked_and_independent_of_geometry() {
        let (mut bytes, _, _) = sample();
        let mut p = Prototype::read(&bytes).unwrap().profile;
        assert_eq!(p.response, GrassResponse::presets());
        p.response[1].0[2] = 7.;
        p.write(&mut bytes.as_mut_slice()).unwrap();
        assert_eq!(Prototype::read(&bytes).unwrap().profile, p);
        p.response[0].0[3] = f32::NAN;
        p.write(&mut bytes.as_mut_slice()).unwrap();
        assert!(Prototype::read(&bytes).is_err());
        bytes[7] = b'3';
        assert!(Prototype::read(&bytes).is_err());
    }
    #[test]
    fn packed_levels_reject_invalid_grids_widths_and_stems() {
        let (mut bytes, _, _) = sample();
        let end = bytes.len();
        for (index, n) in [(end - 10, 2), (end - 24, 3)] {
            let saved = bytes[index..index + 10].to_vec();
            for (offset, bad) in [(0, 0), (8, 5 - n), (9, 2)] {
                bytes[index + offset] = bad;
                assert!(Prototype::read(&bytes).is_err());
                bytes[index..index + 10].copy_from_slice(&saved);
            }
            bytes[index + 4..index + 8].copy_from_slice(&0.255f32.to_le_bytes());
            assert!(Prototype::read(&bytes).is_err());
            bytes[index..index + 10].copy_from_slice(&saved);
        }
        assert!(Prototype::read(&bytes).is_ok());
    }
    #[test]
    fn incomplete_and_unbounded_packages_are_rejected() {
        let mut bytes = vec![];
        Profile {
            side: 4,
            flex: 0.6,
            response: GrassResponse::presets(),
            ends: [1., 5., 15., 40., 100.],
            fade: [0.2; 5],
        }
        .write(&mut bytes)
        .unwrap();
        for i in 0..=bytes.len() {
            assert!(Prototype::read(&bytes[..i]).is_err());
        }
        bytes[8] = 5;
        assert!(Prototype::read(&bytes).is_err());
    }
}
