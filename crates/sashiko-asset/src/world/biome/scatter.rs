//! Candidate addresses use the global sample lattice. Neither load order,
//! biome dominance nor a cell's accepted count contributes to the RNG.
use super::super::{BiomeMap, Generated, scatter::MAX_GENERATED};
use super::*;
use environment::{mix, noise, seed_for, unit};
use std::collections::HashMap;

const MAX_TRIALS: usize = 32 << 20;

#[derive(Default)]
struct Candidates {
    items: Vec<Generated>,
    trials: usize,
}

impl Candidates {
    fn reserve_trials(&mut self, count: usize) -> io::Result<()> {
        self.trials = self.trials.saturating_add(count);
        if self.trials > MAX_TRIALS {
            return Err(invalid("scatter trial budget exceeded"));
        }
        Ok(())
    }

    fn push(&mut self, item: Generated) -> io::Result<()> {
        if self.items.len() >= MAX_GENERATED {
            return Err(invalid("scatter instance budget exceeded"));
        }
        self.items.push(item);
        Ok(())
    }

    fn resolve(mut self, map: &mut BiomeMap, rules: &[&ScatterRule]) -> io::Result<()> {
        // Suppressed candidates never entered the pool. Fixed transforms
        // claim space first, with stable ID as the tie-breaker in each set.
        self.items.sort_unstable_by_key(|g| (!g.pinned, g.id));
        if self.items.windows(2).any(|p| p[0].id == p[1].id) {
            return Err(invalid("scatter ID collision"));
        }
        // A single global bin grid per stratum, not a per-cell pass.
        // Each search visits at most nine bins. Zero-spacing ground cover
        // is independent of the overstorey and skips the index entirely.
        let mut widths = [0.0f32; 2];
        for r in rules {
            let w = &mut widths[usize::from(r.ground_cover)];
            *w = w.max(r.spacing_m);
        }
        let mut occupied = HashMap::<(usize, i32, i32), Vec<([f32; 2], f32)>>::new();
        for g in self.items {
            let r = rules[g.rule as usize];
            let layer = usize::from(r.ground_cover);
            let width = widths[layer];
            if width > 0. {
                let [x, z] = g.xz.map(|v| (v / width).floor() as i32);
                let overlaps = (z.saturating_sub(1)..=z.saturating_add(1)).any(|j| {
                    (x.saturating_sub(1)..=x.saturating_add(1)).any(|i| {
                        occupied.get(&(layer, i, j)).is_some_and(|near| {
                            near.iter().any(|&(p, radius)| {
                                let d = r.spacing_m.max(radius);
                                let dx = g.xz[0] - p[0];
                                let dz = g.xz[1] - p[1];
                                dx * dx + dz * dz < d * d
                            })
                        })
                    })
                });
                if overlaps {
                    if g.pinned {
                        return Err(invalid(format!(
                            "pinned instance {:016x} violates spacing",
                            g.id
                        )));
                    }
                    continue;
                }
                occupied
                    .entry((layer, x, z))
                    .or_default()
                    .push((g.xz, r.spacing_m));
            }
            let cell = map
                .grid()
                .region(g.xz)
                .ok_or_else(|| invalid("scatter coordinate out of bounds"))?;
            map.scatter.entry(cell).or_default().push(g);
            map.profile.generated += 1;
        }
        // The persisted form always uses ID order, even in mixed cells.
        for cell in map.scatter.values_mut() {
            if cell.first().is_some_and(|g| g.pinned) {
                cell.sort_unstable_by_key(|g| g.id);
            }
        }
        Ok(())
    }
}

impl BiomeSource {
    pub(super) fn scatter(
        &self,
        defs: &BTreeMap<String, BiomeDefinition>,
        map: &mut BiomeMap,
        provider: &impl EnvironmentProvider,
    ) -> io::Result<()> {
        let mut pool = Candidates::default();
        let grid = map.grid();
        let [w, h] = map.size();
        let step = f32::from(grid.step_m);
        let area = step * step;
        for (&id, edit) in &self.edits.instances {
            if let InstanceEdit::Pin {
                rule,
                xz,
                yaw,
                scale,
            } = edit
            {
                let slot = map
                    .rules()
                    .iter()
                    .position(|v| v.id == *rule)
                    .ok_or_else(|| invalid("missing pinned rule"))?;
                if !provider.allows(&self.catalog.rules[rule], *xz, *scale)
                    || provider
                        .routes()
                        .and_then(|routes| routes.at(*xz))
                        .is_some()
                {
                    return Err(invalid(format!(
                        "pinned instance {id:016x} conflicts with protected space"
                    )));
                }
                pool.push(Generated {
                    id,
                    rule: slot as u8,
                    pinned: true,
                    xz: *xz,
                    yaw: *yaw,
                    scale: *scale,
                })?;
            }
        }
        for (slot, (name, rule)) in self.catalog.rules.iter().enumerate() {
            let seed = seed_for(self.catalog.seed, name);
            let rates = defs
                .values()
                .enumerate()
                .filter_map(|(i, d)| d.scatter.get(name).filter(|v| **v > 0.).map(|&v| (i, v)))
                .collect::<Vec<_>>();
            if rates.is_empty() {
                continue;
            }
            let conditions = rule
                .conditions
                .iter()
                .map(|(key, c)| {
                    let column = map
                        .fields()
                        .iter()
                        .position(|f| f == key)
                        .expect("resolved environment field");
                    (column, c)
                })
                .collect::<Vec<_>>();
            let trials = (area * rule.candidates_per_m2).ceil() as usize;
            pool.reserve_trials(trials.saturating_mul((w - 1) * (h - 1)))?;
            let mut multiplier = None;
            for (p, values) in &self.edits.density {
                if let Some(&v) = values.get(name) {
                    let offset = |i: usize| {
                        (i32::from(p[i]) - grid.origin[i] / i32::from(grid.step_m)) as usize
                    };
                    multiplier.get_or_insert_with(|| vec![1.; w * h])[offset(1) * w + offset(0)] =
                        v;
                }
            }
            for z in 0..h - 1 {
                for x in 0..w - 1 {
                    let p = blend::point(grid, w, z * w + x);
                    let address = (u64::from(p[0] as u16) << 48) | (u64::from(p[1] as u16) << 32);
                    for k in 0..trials {
                        let id = mix(seed ^ (address | k as u64));
                        let xz = std::array::from_fn(|i| {
                            (f32::from(p[i]) + unit(id ^ (i + 1) as u64)) * step
                        });
                        if grid.region(xz).is_none() {
                            continue; // rounded to the far edge
                        }
                        let Some(sample) = map.sample(xz) else {
                            continue;
                        };
                        let mut density: f32 = rates
                            .iter()
                            .map(|&(i, v)| v * sample.weight(i).unwrap())
                            .sum();
                        if density == 0. {
                            continue;
                        }
                        // Keep the same rounding for a unit multiplier even
                        // if a remote edit introduces the first painted point.
                        density *= if let Some(m) = &multiplier {
                            sample
                                .mix
                                .into_iter()
                                .zip(sample.indices)
                                .map(|(t, i)| t * m[i])
                                .sum::<f32>()
                        } else {
                            sample.mix.into_iter().sum::<f32>()
                        };
                        for &(column, condition) in &conditions {
                            density *= condition.weight(sample.environment_at(column));
                        }
                        if density == 0. {
                            continue;
                        }
                        if let Some(width) = rule.cluster_m {
                            density *= (1. + 1.8 * noise(seed, xz, width)).max(0.);
                        }
                        let probability =
                            density.min(rule.candidates_per_m2) * area / trials as f32;
                        if unit(id ^ 3) >= probability {
                            continue;
                        }
                        if let Some(edit) = self.edits.instances.get(&id) {
                            if edit.rule() != name {
                                return Err(invalid(format!(
                                    "override rule mismatch for {id:016x}"
                                )));
                            }
                            continue;
                        }
                        let scale = rule.scale[0] + unit(id ^ 4) * (rule.scale[1] - rule.scale[0]);
                        // Thin the shoulder with an independent deterministic sample.
                        // No candidate in a bed or on the road survives. Pins are checked above.
                        if provider.allows(rule, xz, scale)
                            && provider
                                .routes()
                                .and_then(|routes| routes.at(xz))
                                .is_none_or(|(_, hit)| unit(id ^ 13) >= hit.weight)
                        {
                            pool.push(Generated {
                                id,
                                rule: slot as u8,
                                pinned: false,
                                xz,
                                yaw: unit(id ^ 5) * std::f32::consts::TAU,
                                scale,
                            })?;
                        }
                    }
                }
            }
        }
        pool.resolve(map, &self.catalog.rules.values().collect::<Vec<_>>())
    }
}
