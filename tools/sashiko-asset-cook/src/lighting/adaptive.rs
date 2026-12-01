//! The pilot samples small triangular interpolation footprints on the original
//! surface. Keep the measurements in model space for cutting, and trace in world space.
use super::*;
use charts::split::{self, Plane};
mod pilot;
mod regions;
use pilot::{Site, evaluate, sites};
use regions::{Group, Regions, group_face};

#[derive(Default, Serialize)]
pub(super) struct Report {
    pilot_points: u64,
    full_density_workspace_fallbacks: usize,
    #[serde(skip)]
    cut_planes: HashMap<usize, HashSet<(usize, u32)>>,
    additional_points: u64,
    front_area_m2_by_tier: [f64; 3],
}

impl Report {
    pub(super) fn planes(&self, root: usize) -> Option<&HashSet<(usize, u32)>> {
        self.cut_planes.get(&root)
    }
}

struct Layout<'a> {
    scene: &'a mut ScenePackage,
    cache: &'a mut MeshCache,
    metrics: &'a mut placement_metrics::Metrics,
    roots: &'a mut Vec<usize>,
    dir: &'a Path,
    preview: bool,
    report: Report,
}

impl Layout<'_> {
    fn collect(
        &mut self,
        regions: Regions,
        part: split::Parts,
        groups: &mut [Group; 3],
        root: usize,
        lod_threshold: Option<f32>,
    ) -> Result<(), Error> {
        let store = ObjectStore::new(self.dir);
        let high = mesh(&store, self.cache, part.mesh)?;
        let low = part
            .lod
            .map(|(r, _)| mesh(&store, self.cache, r))
            .transpose()?;
        match regions {
            Regions::Uniform(tier) => {
                let group = &mut groups[tier];
                group.high.extend(&high)?;
                if lod_threshold.is_some() {
                    group.low.extend(low.as_deref().unwrap_or(&high))?;
                }
                group.shadows.extend(part.shadows);
            }
            Regions::Cut(plane, children) => {
                self.report.cut_planes.entry(root).or_default().insert((
                    plane.axis,
                    if plane.edge == 0. {
                        0
                    } else {
                        plane.edge.to_bits()
                    },
                ));
                // Intermediate cuts are only inputs to the final density groups.
                let halves = split::partition_at(
                    plane,
                    &high,
                    lod_threshold.map(|p| (low.as_deref().unwrap_or(&high), p)),
                    &part.shadows,
                    self.dir,
                    self.cache,
                    true,
                )?;
                for (child, region) in halves.into_iter().zip(*children) {
                    self.collect(region, child, groups, root, lod_threshold)?;
                }
            }
        }
        Ok(())
    }

    fn assign(
        &mut self,
        id: usize,
        tier: usize,
        local: f64,
        world: f64,
        source: &MeshBlob,
    ) -> Result<(), Error> {
        let factor = 1. / f64::from(4 >> tier);
        self.metrics.placements[id] = Some(local * factor);
        self.metrics.world_density[id] = Some(world * factor);
        let t = transform(self.scene.placements[id].transform)?;
        for tri in source.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| {
                Vec3::from(t.transform_point(source.vertices[i as usize].position)).as_dvec3()
            });
            self.report.front_area_m2_by_tier[tier] += (b - a).cross(c - a).length() * 0.5;
        }
        Ok(())
    }

    fn faces(
        &mut self,
        id: usize,
        high: &MeshBlob,
        samples: &[Site],
        local: f64,
        world: f64,
    ) -> Result<(), Error> {
        if let Some(first) = samples.first()
            && samples.iter().all(|s| s.tier == first.tier)
        {
            return self.assign(id, first.tier, local, world, high);
        }
        let mut groups: [Group; 3] = Default::default();
        let planes = self.report.cut_planes.entry(id).or_default();
        let mut cursor = 0;
        for (face_id, indices) in high.indices.as_chunks::<3>().0.iter().enumerate() {
            let tri = indices.map(|i| high.vertices[i as usize]);
            let count = samples[cursor..].partition_point(|site| site.face == face_id);
            let sites = &samples[cursor..cursor + count];
            cursor += count;
            if sites.is_empty() {
                // Preserve authored degenerate triangles alongside the coarse group.
                for v in tri {
                    groups[0].high.push(v)?;
                }
                continue;
            }
            let tier = sites[0].tier;
            let region = if sites.iter().all(|s| s.tier == tier) {
                Regions::Uniform(tier)
            } else {
                let (lo, hi) = bounds(tri.iter().map(|v| v.position.into()));
                Regions::plan(
                    &mut sites.iter().collect::<Vec<_>>(),
                    lo,
                    hi,
                    (16. / local) as f32,
                )
            };
            group_face(&tri, region, &mut groups, planes)?;
        }
        self.publish_groups(id, groups, None, local, world)
    }

    fn apply(&mut self, id: usize, regions: Regions, local: f64, world: f64) -> Result<(), Error> {
        let prim = self.scene.placements[id].primitive;
        let reference = self.scene.primitives[prim].mesh;
        let store = ObjectStore::new(self.dir);
        let high = mesh(&store, self.cache, reference)?;
        if let Regions::Uniform(tier) = regions {
            return self.assign(id, tier, local, world, &high);
        }
        let lod = self
            .scene
            .mesh_lods
            .iter()
            .find(|l| l.source == reference)
            .map(|l| (l.reduced, l.min_pixels));
        let shadows = self
            .scene
            .virtual_shadow_meshes
            .get(&reference.hash)
            .cloned()
            .unwrap_or_default();
        let mut groups = Default::default();
        self.collect(
            regions,
            split::Parts {
                mesh: reference,
                lod,
                shadows,
            },
            &mut groups,
            id,
            lod.map(|(_, p)| p),
        )?;
        self.publish_groups(id, groups, lod, local, world)
    }

    fn publish_groups(
        &mut self,
        id: usize,
        groups: [Group; 3],
        lod: Option<(BlobRef, f32)>,
        local: f64,
        world: f64,
    ) -> Result<(), Error> {
        let prim = self.scene.placements[id].primitive;
        let reference = self.scene.primitives[prim].mesh;
        let store = ObjectStore::new(self.dir);
        let mut placement = self.scene.placements[id].clone();
        if lod.is_some() && placement.lod_world_bounds.is_none() {
            placement.lod_world_bounds = Some(lod_bounds(
                &placement,
                mesh(&store, self.cache, reference)?.as_ref(),
            )?);
        }
        for (index, (tier, group)) in groups
            .into_iter()
            .enumerate()
            .filter(|(_, g)| !g.high.indices.is_empty())
            .enumerate()
        {
            let high = group.high.finish();
            let child = if index == 0 {
                self.scene.placements[id] = placement.clone();
                id
            } else {
                self.roots.push(id);
                self.metrics.world_density.push(None);
                self.metrics.placements.push(None);
                self.scene.placements.push(placement.clone());
                self.scene.placements.len() - 1
            };
            self.assign(child, tier, local, world, &high)?;
            let r = tiles::save_mesh(high, self.dir, self.cache, self.preview)?;
            let reduced = if let Some((_, threshold)) = lod {
                let small =
                    tiles::save_mesh(group.low.finish(), self.dir, self.cache, self.preview)?;
                (small != r).then_some((small, threshold))
            } else {
                None
            };
            if !self.preview {
                for &piece in &group.shadows {
                    let shadow = mesh(&store, self.cache, piece)?;
                    object(self.dir, &shadow.encode()?)?;
                }
            }
            let parts = split::Parts {
                mesh: r,
                lod: reduced,
                shadows: group.shadows,
            };
            self.scene.placements[child].primitive = split::register_part(self.scene, prim, parts)?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare(
    scene: &mut ScenePackage,
    inputs: &BakeInputs,
    metrics: &mut placement_metrics::Metrics,
    roots: &mut Vec<usize>,
    sources: &[sides::Source],
    dir: &Path,
    cache: &mut MeshCache,
    preview: bool,
) -> Result<Report, Error> {
    let start = Instant::now();
    let mut fast = inputs
        .world
        .prepare_surface_bake([inputs.light], inputs.backend, 16)?;
    let mut confirm = inputs
        .world
        .prepare_surface_bake([inputs.light], inputs.backend, 128)?;
    let mut layout = Layout {
        scene,
        metrics,
        roots,
        cache,
        dir,
        preview,
        report: Report::default(),
    };
    let store = ObjectStore::new(dir);
    let mut samples = Vec::new();
    for (id, source) in sources.iter().enumerate() {
        let Some(world) = layout.metrics.world_density[id] else {
            continue;
        };
        let local = layout.metrics.placements[id].unwrap();
        let p = &layout.scene.placements[id];
        let t = transform(p.transform)?;
        let reference = layout.scene.primitives[p.primitive].mesh;
        let high = mesh(&store, layout.cache, reference)?;
        samples.clear();
        if !(world as f32).is_normal() || !(local as f32).is_normal() {
            return Err(format!("adaptive density out of range at placement {id}").into());
        }
        let mut complete = sites(&high, t, world as f32, true, &mut samples)?;
        let (lo, hi) = bounds(high.vertices.iter().map(|v| v.position.into()));
        if complete
            && let Some(lod) = layout
                .scene
                .mesh_lods
                .iter()
                .find(|l| l.source == reference)
        {
            let low = mesh(&store, layout.cache, lod.reduced)?;
            complete = sites(&low, t, world as f32, false, &mut samples)?;
        }
        if !complete {
            layout.report.full_density_workspace_fallbacks += 1;
            layout.apply(id, Regions::Uniform(2), local, world)?;
            continue;
        }
        evaluate(
            &mut samples,
            source.back,
            world as f32,
            &mut fast,
            &mut confirm,
            &mut layout.report,
        )?;
        if !layout
            .scene
            .mesh_lods
            .iter()
            .any(|lod| lod.source == reference)
            && !layout
                .scene
                .virtual_shadow_meshes
                .contains_key(&reference.hash)
        {
            layout.faces(id, &high, &samples, local, world)?;
            continue;
        }
        // Only cut where high-detail geometry exists on both sides. LOD-only
        // support outside the detailed mesh is conservatively assigned to its edge.
        let plan = Regions::plan(
            &mut samples.iter().collect::<Vec<_>>(),
            lo,
            hi,
            (64. / local) as f32,
        );
        layout.apply(id, plan, local, world)?;
    }
    fast.finish()?;
    confirm.finish()?;
    layout.metrics.reference.clear();
    for (p, density) in layout
        .scene
        .placements
        .iter()
        .zip(&layout.metrics.placements)
    {
        if let Some(d) = density {
            let hash = layout.scene.primitives[p.primitive].mesh.hash;
            let r = layout.metrics.reference.entry(hash).or_insert(*d);
            *r = r.min(*d);
        }
    }
    eprintln!(
        "Adaptive surface pilot and cuts: {:.3}s {}",
        start.elapsed().as_secs_f64(),
        serde_json::to_string(&layout.report)?
    );
    Ok(layout.report)
}
