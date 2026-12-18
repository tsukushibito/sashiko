use super::{Frame, Plane};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

/// A game can publish groups.json before opening its controller. A merged
/// object can then be traced back to original placements even while paused.
pub type Groups = BTreeMap<String, Vec<Value>>;

pub fn members(
    root: &std::path::Path,
    object: &str,
    offset: usize,
    limit: usize,
) -> crate::Result<Value> {
    let groups: Groups = crate::read_json(&root.join("groups.json"))?;
    let values = groups.get(object).ok_or("unknown group")?;
    let start = offset.min(values.len());
    let end = (start + limit.clamp(1, 32)).min(values.len());
    Ok(
        json!({"object":object,"total":values.len(),"members":&values[start..end],
        "next":(end<values.len()).then_some(end)}),
    )
}

#[derive(Serialize)]
struct Visible<'a> {
    object: &'a str,
    area: u32,
    /// Inclusive top-left and bottom-right coordinates.
    bounds: [u32; 4],
    /// One visible sample on the largest part, suitable for a subsequent pick.
    pixel: [u32; 2],
    levels: Vec<u8>,
    #[serde(skip)]
    largest: u32,
}

impl Frame {
    /// Rank stable placements, grouping visible submeshes and both members
    /// of a dithered LOD transition. An occluded draw has no visible area.
    /// With a level filter, count and pick only the surviving pixels of that
    /// level, even if another part of the same placement covers more area.
    pub fn objects(&self, prefix: &str, lod: Option<u8>, offset: usize, limit: usize) -> Value {
        let w = self.info.scene[0];
        let mut samples = HashMap::new();
        for (i, b) in self
            .plane(Plane::Identity)
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            let token = u32::from_le_bytes(*b);
            if token == 0 {
                continue;
            }
            let (x, y) = (i as u32 % w, i as u32 / w);
            let (area, b) = samples.entry(token).or_insert((0, [x, y, x, y]));
            *area += 1;
            b[0] = b[0].min(x);
            b[2] = b[2].max(x);
            b[3] = y;
        }
        let mut grouped = BTreeMap::new();
        let mut representative = HashMap::new();
        for part in self.parts().iter().filter(|p| {
            p.object.starts_with(prefix) && lod.is_none_or(|level| p.lod == Some(level))
        }) {
            let Some(&(area, b)) = samples.get(&part.token) else {
                continue;
            };
            let g = grouped.entry(part.object.as_str()).or_insert(Visible {
                object: &part.object,
                area: 0,
                bounds: b,
                pixel: [0; 2],
                levels: Vec::new(),
                largest: 0,
            });
            g.area += area;
            if area > g.largest {
                g.largest = area;
                representative.insert(g.object, part.token);
            }
            if let Some(l) = part.lod
                && !g.levels.contains(&l)
            {
                g.levels.push(l);
            }
            for (j, v) in b.into_iter().enumerate() {
                g.bounds[j] = if j < 2 {
                    g.bounds[j].min(v)
                } else {
                    g.bounds[j].max(v)
                };
            }
        }
        let mut visible = grouped.into_values().collect::<Vec<_>>();
        visible.sort_by_key(|g| std::cmp::Reverse(g.area));
        let limit = limit.clamp(1, 32);
        let start = offset.min(visible.len());
        let end = (start + limit).min(visible.len());
        // A box centre can be a hole or belong to another placement.
        // Return a real covered pixel, halfway through the largest part.
        let mut targets = HashMap::new();
        for item in &mut visible[start..end] {
            targets.insert(representative[item.object], (item.largest / 2, item));
        }
        for (i, b) in self
            .plane(Plane::Identity)
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            if targets.is_empty() {
                break;
            }
            let token = u32::from_le_bytes(*b);
            if let Some((n, item)) = targets.get_mut(&token) {
                if *n == 0 {
                    item.pixel = [i as u32 % w, i as u32 / w];
                    targets.remove(&token);
                } else {
                    *n -= 1;
                }
            }
        }
        json!({"frame":self.info.frame,"space":"scene","total":visible.len(),
            "objects": &visible[start..end],"next":(end<visible.len()).then_some(end)})
    }
}
