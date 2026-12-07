use std::{fs, path::Path};

use super::Result;

pub const LOG_BYTES: usize = 11968 * 24 * 9 * 4;

pub struct Replay {
    pub first: u32,
    pub second: u32,
    fields: u32,
    begin: usize,
    end: usize,
    corner_channel: Option<u32>,
}

impl Replay {
    pub fn apply_tile(&self, atlas: &mut [u8], tile: &[u8]) -> Result<()> {
        if self.begin + 1 != self.end || tile.len() != 64 * 16 {
            return Err("one bordered light tile required".into());
        }
        let start = self.begin * 321 * 16;
        atlas[start..start + tile.len()].copy_from_slice(tile);
        Ok(())
    }
    pub fn list(file: &Path) -> Result<Vec<Self>> {
        fs::read_to_string(file)?
            .lines()
            .map(|line| {
                let numbers = line
                    .split_whitespace()
                    .map(str::parse)
                    .collect::<std::result::Result<Vec<u32>, _>>()?;
                let [first, second, fields, begin, end, ref diagnostic @ ..] = numbers[..] else {
                    return Err("invalid replay row".into());
                };
                if !(180..360).contains(&first)
                    || !(180..360).contains(&second)
                    || fields > 3
                    || begin > end
                    || end > 11968
                    || diagnostic.len() > 1
                    || diagnostic.first().is_some_and(|v| *v >= 32)
                {
                    return Err("invalid atlas selection".into());
                }
                Ok(Self {
                    first,
                    second,
                    fields,
                    begin: begin as usize,
                    end: end as usize,
                    corner_channel: diagnostic.first().copied(),
                })
            })
            .collect()
    }

    pub fn atlas(&self, states: &Path) -> Result<Vec<u8>> {
        let read = |i| -> Result<Vec<u8>> {
            let data = fs::read(states.join(format!("atlas-{i}.bin")))?;
            if data.len() != 11968 * 321 * 16 {
                return Err("invalid atlas".into());
            }
            Ok(data)
        };
        let mut first = read(self.first)?;
        if let Some(code) = self.corner_channel {
            // Only the private receiver shader consumes this unused alpha word.
            for tile in first.chunks_exact_mut(321 * 16) {
                tile[12..16].copy_from_slice(&(code as f32).to_le_bytes());
            }
        }
        if self.fields == 0 || self.first == self.second {
            return Ok(first);
        }
        let second = read(self.second)?;
        let lo = if self.fields == 2 { 64 } else { 0 };
        let hi = if self.fields == 1 { 64 } else { 321 };
        for p in self.begin..self.end {
            let range = (p * 321 + lo) * 16..(p * 321 + hi) * 16;
            first[range.clone()].copy_from_slice(&second[range]);
        }
        Ok(first)
    }
}
