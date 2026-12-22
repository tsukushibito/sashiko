use super::*;
use sashiko_terrain::BedrockMap;

impl TerrainCook {
    pub(super) fn rebuild_strata(
        &mut self,
        previous: Option<&Self>,
        changes: &mut TerrainChangeSet,
        dirty: &[Option<Region>],
    ) -> io::Result<()> {
        let g = self.surface.grid();
        let old = previous.and_then(Self::bedrock).filter(|m| m.grid() == g);
        let (Some(settings), Some(history)) = (&self.document.bedrock, &self.history) else {
            if previous.is_some_and(|p| p.bedrock.is_some()) {
                changes.bedrock = g.tiles().collect();
            }
            return Ok(());
        };
        // Placing or pinning an outcrop has no effect on the underlying
        // geological map. Keep the neighbour halo for actual bed edits.
        let same_sites = previous
            .and_then(|p| p.document.bedrock.as_ref())
            .is_some_and(|b| {
                b.fallback == settings.fallback
                    && b.exfoliation_m == settings.exfoliation_m
                    && b.joint_azimuth_deg == settings.joint_azimuth_deg
                    && b.joint_spacing_m == settings.joint_spacing_m
                    && b.weathering == settings.weathering
            });
        let mut recompute = vec![old.is_none() || !same_sites; g.tile_count()];
        let patches: Vec<_> = settings
            .patches
            .iter()
            .map(|p| (p, Path::new(&p.area)))
            .collect();
        if same_sites && let Some(before) = previous.and_then(|p| p.document.bedrock.as_ref()) {
            // Old and new extents both matter on deletion, reordering and undo.
            let a = &before.patches;
            let b = &settings.patches;
            for index in 0..a.len().max(b.len()) {
                if a.get(index) == b.get(index) {
                    continue;
                }
                for patch in [a.get(index), b.get(index)].into_iter().flatten() {
                    let area = Region::around(g, &Path::new(&patch.area));
                    for (id, mark) in g.tiles().zip(&mut recompute) {
                        *mark |= area.intersect(Region::tile(g, id)).is_some();
                    }
                }
            }
        }
        for (mark, changed) in recompute.iter_mut().zip(dirty) {
            *mark |= changed.is_some();
        }
        for &id in &changes.shading {
            recompute[g.tile_index(id).unwrap()] = true;
        }
        // A drainage cell also supplies the east/south edge of its west/north
        // neighbours. Include the shared corner for edits upstream of the patch.
        for &[x, z] in &changes.drainage {
            for v in z.saturating_sub(1)..=z {
                for u in x.saturating_sub(1)..=x {
                    recompute[g.tile_index([u, v]).unwrap()] = true;
                }
            }
        }
        let mut masks = prepare_layers(&self.document);
        // Grading depends on earlier elevations. Replay those layers with
        // exactly the same smoothing halo used for the final surface.
        let graded = masks.iter().flat_map(|l| &l.strokes).any(|(_, _, e)| {
            matches!(
                e,
                TerrainEffect::Road {
                    grading: Some(_),
                    ..
                }
            )
        });
        let pad = if graded { halo(&self.document) } else { 0 };
        for layer in &mut masks {
            layer.strokes.retain(|(_, _, e)| {
                graded
                    || matches!(
                        e,
                        TerrainEffect::Protect { .. }
                            | TerrainEffect::Restore
                            | TerrainEffect::Road { .. }
                            | TerrainEffect::River { .. }
                    )
            });
        }
        let mut tiles = Vec::with_capacity(g.tile_count());
        let width = g.dimensions()[0];
        for (id, update) in g.tiles().zip(recompute) {
            let prior = old.and_then(|m| m.tile(id));
            if !update && let Some(tile) = prior {
                tiles.push(tile.clone());
                continue;
            }
            let region = Region::tile(g, id);
            let mut mask = Raster::new(&self.source, region.expand(g, pad), &self.document.palette);
            for layer in &masks {
                mask.apply(layer);
            }
            let sites: Arc<[_]> = region
                .points()
                .map(|p| {
                    let pixel = mask.data[mask.region.index(p)];
                    let drainage = self
                        .drainage
                        .as_ref()
                        .and_then(|map| map.index(g.world(p)).map(|index| &map.cells()[index]));
                    settings.sample(
                        self.document.recipe.seed,
                        &self.surface,
                        drainage,
                        bedrock::Site {
                            point: p,
                            movement: history[p[1] * width + p[0]],
                            graded_m: pixel.graded_m,
                            earthwork_m: self.layers.vertex(p).elevation
                                - self.source.vertex(p).elevation,
                            road: pixel.road,
                            bank: pixel.bank,
                            protection: pixel.protection,
                        },
                        &patches,
                    )
                })
                .collect();
            if let Some(same) = prior.filter(|p| **p == sites) {
                tiles.push(same.clone());
            } else {
                changes.bedrock.push(id);
                tiles.push(sites);
            }
        }
        self.bedrock = Some(BedrockMap::from_tiles(g, tiles).map_err(invalid)?);
        Ok(())
    }
}
