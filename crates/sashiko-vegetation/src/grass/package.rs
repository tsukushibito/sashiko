//! Distribution format. Mesh streams and mip chains are borrowed from the
//! verified asset while uploading. No editor document is needed at playback.
use std::io::{self, Write};

pub const SIDE: usize = 2048;
pub const MAP_BYTES: usize = 4 * (2048 * 2048 + 1024 * 1024 + 512 * 512 + 256 * 256 + 128 * 128);
pub const FAR: usize = 64;
const TAG: &[u8; 8] = b"SASGRS01";
pub const DIVISIONS: [usize; 5] = [4, 2, 2, 1, 1];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub side: usize,
    pub flex: f32,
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
        for value in [self.flex].into_iter().chain(self.ends).chain(self.fade) {
            out.write_all(&value.to_le_bytes())?;
        }
        Ok(())
    }
}
pub struct Cell<'a> {
    pub vertices: &'a [[u8; 48]],
    pub faces: &'a [[u8; 4]],
}
pub struct Prototype<'a> {
    pub profile: Profile,
    pub footprint: &'a [[u8; 4]],
    pub images: [&'a [u8]; 5],
    pub lod: [Vec<Cell<'a>>; 5],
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
            return Err(bad());
        }
        let side = word(&mut src)?;
        let mut nums = [0.; 11];
        for v in &mut nums {
            *v = f32::from_bits(word(&mut src)? as u32);
        }
        let profile = Profile {
            side,
            flex: nums[0],
            ends: nums[1..6].try_into().unwrap(),
            fade: nums[6..].try_into().unwrap(),
        };
        if !(1..=4).contains(&side)
            || !(0.0..=1.).contains(&profile.flex)
            || !profile.ends.iter().all(|x| (0.1..=112.).contains(x))
            || !profile.ends.windows(2).all(|x| x[0] < x[1])
            || !profile.fade.iter().all(|x| (0.01..=0.5).contains(x))
        {
            return Err(bad());
        }
        let footprint = take(&mut src, FAR * FAR * 4)?.as_chunks::<4>().0;
        let mut images = [&[][..]; 5];
        for map in &mut images {
            *map = take(&mut src, MAP_BYTES)?;
        }
        let mut lod = std::array::from_fn(|_| Vec::new());
        for (cells, n) in lod.iter_mut().zip(DIVISIONS) {
            let mut remaining = 3_500_000usize;
            for _ in 0..(side * n).pow(2) {
                let v = word(&mut src)?;
                let i = word(&mut src)?;
                remaining = remaining.checked_sub(v).ok_or_else(bad)?;
                if (v == 0) != (i == 0) || i > v * 6 || !i.is_multiple_of(3) {
                    return Err(bad());
                }
                let vertices = take(&mut src, v * 48)?.as_chunks::<48>().0;
                let faces = take(&mut src, i * 4)?.as_chunks::<4>().0;
                if faces.iter().any(|&w| u32::from_le_bytes(w) as usize >= v) {
                    return Err(bad());
                }
                cells.push(Cell { vertices, faces });
            }
        }
        if !src.is_empty() {
            return Err(bad());
        }
        Ok(Self {
            profile,
            footprint,
            images,
            lod,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_and_unbounded_packages_are_rejected() {
        let mut bytes = vec![];
        Profile {
            side: 4,
            flex: 0.6,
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
