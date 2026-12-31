use super::*;
use sashiko::landscape::render::ProbeCoverage;
use sashiko::landscape::{Habitat, StreamSurface, TerrainPhysics, TerrainSurface};
use sashiko::terrain::{HydrologyMap, TerrainChangeSet, WaterSheet};
use sashiko_renderer_pbr::passes::water::WaterMesh;
use sashiko_world_review_core::edit_timing;
use std::sync::Arc;

type PreparedDraw = (
    Geometry,
    Option<sashiko_renderer_pbr::mesh::MeshData>,
    textures::SurfaceMaps,
);
type PreparedEdit = (lab::Ground, TerrainChangeSet, Option<PreparedDraw>);

// Results that do not depend on final pool membership. No renderer
// reference crosses the thread boundary, including on the error paths.
struct StagedBed {
    changes: TerrainChangeSet,
    physics: Arc<TerrainPhysics>,
    habitat: Arc<Habitat>,
    geo: Geometry,
    surface: textures::SurfaceMaps,
    channel: WaterMesh,
    stream: Arc<StreamSurface>,
}

fn stage_bed(
    rt: &mut TerrainRenderer,
    renderer: &mut WindowRenderer,
    detail: &TerrainDetail,
    drainage: &HydrologyMap,
    river: &WaterSheet,
) -> Result<StagedBed> {
    let old = &rt.ground;
    let changes = detail.changes_from(&old.detail);
    let models = rt.models.as_ref();
    let cover = &rt.cover;
    let normals = &rt.stone_normals;
    let gi = (rt.light != Light::Ibl).then_some(ProbeCoverage::Site);
    let (physics, channel, habitat, (geo, surface)) = std::thread::scope(|scope| -> Result<_> {
        let physics = std::thread::Builder::new()
            .name("terrain-physics".into())
            .spawn_scoped(scope, || {
                old.edited_physics(detail, &changes)
                    .map_err(|e| e.to_string())
            })?;
        let water = std::thread::Builder::new()
            .name("terrain-channel".into())
            .spawn_scoped(scope, || {
                let stream = old
                    .edited_stream(detail, river)
                    .map_err(|e| e.to_string())?;
                geometry::channel(detail, river, &stream)
                    .map(|channel| (channel, stream))
                    .map_err(|e| e.to_string())
            })?;
        edit_timing::step("habitat");
        let habitat = old.edited_habitat(detail, drainage, &changes)?;
        let view = TerrainSurface {
            bedrock: old.bedrock.as_ref(),
            rocks: old.rocks.as_deref(),
            scene: &old.scene,
            detail,
            habitat: &habitat,
            river,
            drainage,
        };
        let prepared = std::thread::scope(|scope| -> Result<_> {
            let geo = std::thread::Builder::new()
                .name("terrain-mesh".into())
                .spawn_scoped(scope, || {
                    Geometry::from_surface(view, models, Some((&changes, cover)), gi, normals)
                        .map_err(|e| e.to_string())
                })?;
            edit_timing::step("wait_idle");
            if !renderer.wait_idle(WAIT)? {
                return Err("waiting for terrain edit boundary".into());
            }
            edit_timing::step("collect_repaint");
            if let Some(probes) = &mut rt.probes {
                probes.collect_repaint(renderer)?;
            }
            edit_timing::step("surface");
            let maps = rt
                .maps
                .prepare(renderer, (old, view), &changes, None, &rt.grass, false);
            edit_timing::step("mesh_join");
            Ok((
                geo.join().map_err(|_| "terrain mesh worker panicked")??,
                maps?,
            ))
        });
        edit_timing::step("worker_join");
        let physics = physics
            .join()
            .map_err(|_| "terrain physics worker panicked")??;
        let channel = water
            .join()
            .map_err(|_| "terrain channel worker panicked")??;
        Ok((physics, channel, habitat, prepared?))
    })?;
    edit_timing::step("drainage_join");
    let (channel, stream) = channel;
    Ok(StagedBed {
        changes,
        physics,
        habitat,
        geo,
        surface,
        channel,
        stream,
    })
}

impl Stage {
    pub(super) fn active_cook(&self) -> &TerrainCook {
        self.cook
            .as_ref()
            .expect("editor and change scenes have a source cook")
    }
    pub(super) fn replace_with(
        &mut self,
        renderer: &mut WindowRenderer,
        cook: TerrainCook,
        baseline: Option<&sashiko::environment::water::TerrainWater>,
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if self.cook.is_none() {
            return Err("published terrain is immutable".into());
        }
        let changed = self.active_cook().document().palette != cook.document().palette
            || self.active_cook().document().substrate != cook.document().substrate;
        if changed {
            studio::restore_palette(&self.map_root, &cook)?;
        }
        let result = self.install_prepared(renderer, cook, baseline, || {
            edit_timing::step("publish");
            let status = publish();
            edit_timing::step("activate");
            status
        });
        edit_timing::step("after_edit");
        if result.is_ok() {
            self.rt.grass.motion.invalidate();
        }
        if result.is_err() && changed {
            studio::restore_palette(&self.map_root, self.active_cook())?;
        }
        result
    }
    fn prepare_edit(
        &mut self,
        renderer: &mut WindowRenderer,
        cook: &TerrainCook,
    ) -> Result<PreparedEdit> {
        let old = &self.rt.ground;
        let doc = cook.document();
        // One reversible CPU bed, with neither GPU registrations nor simulation
        // state. The new case revision always owns its own coarse snapshot.
        if let Some((cached, prior)) = &self.previous_bed
            && cook.reuse_bed(cached)
        {
            let detail = cook.prepared()?.detail.clone();
            let delta = old.changes_to(&detail, cook.bedrock(), cook.rocks().map(AsRef::as_ref));
            let ground = lab::Ground {
                atlas: None,
                bedrock: cook.bedrock().cloned(),
                rocks: cook.rocks().cloned(),
                detail,
                scene: doc.scene.clone(),
                pools: prior.pools.clone(),
                stream: prior.stream.clone(),
                physics: prior.physics.clone(),
                habitat: prior.habitat.clone(),
            };
            return Ok((ground, delta, None));
        }
        // Only overlap independent work on the same scene and material set.
        // Other changes use the complete asset transaction below.
        if doc.scene == old.scene
            && doc.bedrock.is_none()
            && old.bedrock.is_none()
            && doc.palette == old.habitat.palette
            && doc.substrate == self.active_cook().document().substrate
            && doc != self.active_cook().document()
            && doc.recipe.grid == old.detail.base().grid()
            && cook
                .hydrology()
                .is_some_and(|m| m.stride() == old.pools.map().stride())
        {
            let current = self.cook.as_ref().ok_or("missing editable terrain")?;
            let staged = cook.prepare_edit(current, |detail, drainage, river| {
                stage_bed(&mut self.rt, renderer, detail, drainage, river)
            })?;
            if let Some(result) = staged {
                let StagedBed {
                    changes,
                    physics,
                    habitat,
                    geo,
                    surface,
                    channel,
                    stream,
                } = result?;
                let bed = cook.prepared()?;
                let ground = lab::Ground {
                    atlas: None,
                    bedrock: cook.bedrock().cloned(),
                    rocks: cook.rocks().cloned(),
                    detail: bed.detail.clone(),
                    scene: doc.scene.clone(),
                    pools: bed.pools.clone().ok_or("missing drainage")?,
                    stream,
                    habitat,
                    physics,
                };
                edit_timing::step("water_mesh");
                let water = geometry::finish_water(channel, &ground, self.rt.bounds)?;
                return Ok((ground, changes, Some((geo, water, surface))));
            }
        }
        cook.prepared_after(self.active_cook())?;
        let (ground, changes) = lab::rebuild(&self.rt.ground, cook)?;
        Ok((ground, changes, None))
    }
    fn install_prepared(
        &mut self,
        renderer: &mut WindowRenderer,
        cook: TerrainCook,
        baseline: Option<&sashiko::environment::water::TerrainWater>,
        publish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        edit_timing::step("prepare_bed");
        let (ground, mut changes, staged) = self.prepare_edit(renderer, &cook)?;
        edit_timing::step("prepare_change");
        let palette_changed = ground.habitat.palette != self.rt.ground.habitat.palette;
        let base_changed = self.active_cook().document().substrate != cook.document().substrate;
        let scene_changed = ground.scene != self.rt.ground.scene;
        let only_paint = scene_changed
            && ground.scene.meadow.is_some()
            && ground.scene.meadow.as_ref().map(|m| &m.stands)
                == self.rt.ground.scene.meadow.as_ref().map(|m| &m.stands)
            && {
                let mut a = ground.scene.clone();
                a.meadow = self.rt.ground.scene.meadow.clone();
                a == self.rt.ground.scene
            };
        let refresh = self.active_cook().document() == cook.document();
        let rocks_changed = !changes.bedrock.is_empty()
            || changes.rocks.surface
            || !changes.rocks.shading.is_empty();
        let plants_changed = self.rt.models.as_ref().is_some_and(|m| m.is_project())
            && (refresh
                || studio::plant_ids(&ground.scene) != studio::plant_ids(&self.rt.ground.scene));
        if palette_changed || base_changed {
            changes.shading = ground.detail.base().grid().tiles().collect();
        }
        if !plants_changed
            && !rocks_changed
            && !scene_changed
            && ground.habitat.palette == self.rt.ground.habitat.palette
            && changes.samples.is_empty()
            && changes.shading.is_empty()
            && changes.drainage.is_empty()
            && changes.collision.is_empty()
        {
            // Layer locks and other metadata-only edits still change the
            // document digest used to bind a saved water checkpoint.
            let mut water = lab::water(&cook, &ground)?;
            water.transfer_from(baseline.unwrap_or(&self.rt.weather.water))?;
            publish()?;
            self.rt.weather.water = water;
            self.rt.ground = ground;
            self.cook = Some(cook);
            return Ok(());
        }
        let prior = &self.rt.ground;
        if !plants_changed
            && !rocks_changed
            && (!scene_changed || only_paint)
            && !base_changed
            && ground.detail.shares_geometry(&prior.detail)
            && ground.habitat.palette == prior.habitat.palette
            && changes.samples.iter().all(|&id| {
                let a = ground.detail.base().tile(id).unwrap();
                let b = prior.detail.base().tile(id).unwrap();
                a.samples()
                    .iter()
                    .zip(b.samples())
                    .all(|(p, q)| p.material == q.material)
            })
        {
            let mut water = lab::water(&cook, &ground)?;
            water.transfer_from(baseline.unwrap_or(&self.rt.weather.water))?;
            // Meadow overrides change placement only. A changed ground cover
            // can also change the dry albedo of the fixed DDGI receivers.
            let repaint = self
                .rt
                .probes
                .as_mut()
                .filter(|_| !changes.samples.is_empty());
            edit_timing::step("paint_surface");
            self.rt.maps.repaint(
                renderer,
                (&self.rt.ground, &ground, &self.rt.grass),
                &changes,
                &mut self.rt.materials,
                &self.rt.handles,
                |renderer| match repaint {
                    Some(probes) => {
                        edit_timing::step("paint_gi");
                        let rays = self.rt.cover.rays(&ground);
                        probes.repaint(renderer, &rays.materials, publish)
                    }
                    None => publish(),
                },
            )?;
            self.rt.weather.water = water;
            self.rt.ground = ground;
            self.cook = Some(cook);
            return Ok(());
        }
        let new_models = if plants_changed {
            studio::prepare_plants(&self.map_root, &ground.scene)?;
            Some(geometry::Models::project(&ground, &self.map_root, None)?)
        } else {
            None
        };
        let source = textures::MaterialSource {
            root: &self.map_root,
            maps: None,
        };
        let mineral = base_changed
            .then(|| -> Result<_> { Ok((source.stone_normals()?, source.uptake()?)) })
            .transpose()?;
        // The river mesh depends on the detailed bed, flow and pool IDs.
        // A material-only edit shares both immutable inputs. For a new bed
        // prepare the two independent CPU meshes together, before GPU work.
        let rebuild_water = !std::sync::Arc::ptr_eq(&ground.pools, &prior.pools)
            || ((ground.scene.stream.is_some() || prior.scene.stream.is_some())
                && !Arc::ptr_eq(&ground.stream, &prior.stream))
            || !ground.detail.shares_geometry(&prior.detail);
        let bounds = self.rt.bounds;
        let mut new_water = lab::water(&cook, &ground)?;
        new_water.transfer_from(baseline.unwrap_or(&self.rt.weather.water))?;
        let camera = self.rt.lens.view(self.rt.extent)?;
        if staged.is_none() {
            edit_timing::step("wait_idle");
            if !renderer.wait_idle(WAIT)? {
                return Err("waiting for terrain edit boundary".into());
            }
            edit_timing::step("collect_repaint");
            if let Some(probes) = &mut self.rt.probes {
                probes.collect_repaint(renderer)?;
            }
        }
        edit_timing::step("prepare_assets");
        let rock_material = self
            .rt
            .outcrop
            .filter(|_| ground.rocks.as_ref().is_some_and(|r| r.mineral_surface))
            .unwrap_or(self.rt.handles[geometry::ROCK]);
        let minerals = changes
            .rocks
            .surface
            .then(|| textures::Minerals::prepare(renderer, &ground))
            .transpose()?;
        let atlas = (palette_changed || base_changed || plants_changed)
            .then(|| {
                textures::Maps::prepare_atlas(
                    renderer,
                    &self.map_root,
                    &ground,
                    base_changed,
                    palette_changed,
                    plants_changed,
                )
            })
            .transpose()?;
        let refresh_grass = plants_changed
            || ground.scene.meadow.as_ref().map(|m| &m.stands)
                != self.rt.ground.scene.meadow.as_ref().map(|m| &m.stands);
        let next_grass = if refresh_grass && self.rt.models.is_some() {
            Some(sashiko::landscape::render::meadow::Grass::load(
                renderer,
                &self.map_root,
                &ground,
                &[], // Editable plots have no fixed grove.
                None,
                &mut self.rt.meshes,
                &mut self.rt.materials,
            )?)
        } else {
            None
        };
        let grass = next_grass.as_ref().unwrap_or(&self.rt.grass);
        // Two bounded CPU tasks only for a bed change. All renderer operations
        // remain on the owning thread. Even on failure join both jobs before
        // discarding the unpublished textures or releasing any plant handles.
        let geometry = || {
            let mut pages = Geometry::build(
                &ground,
                new_models.as_ref().or(self.rt.models.as_ref()),
                (!plants_changed).then_some((&changes, &self.rt.cover)),
                (self.rt.light != Light::Ibl).then_some(ProbeCoverage::Site),
                mineral
                    .as_ref()
                    .map(|v| &v.0)
                    .unwrap_or(&self.rt.stone_normals),
            )?;
            if changes.rocks.surface {
                pages.ensure_edit_slot()?;
            }
            Result::Ok(pages)
        };
        let maps = || {
            self.rt.maps.prepare(
                renderer,
                (prior, ground.surface()),
                &changes,
                atlas.as_ref(),
                grass,
                refresh_grass,
            )
        };
        edit_timing::step("prepare_draw");
        let prepared = if let Some(draw) = staged {
            Ok(draw)
        } else {
            std::thread::scope(|scope| -> Result<_> {
                let mut maps = maps;
                if !rebuild_water {
                    return Ok((geometry()?, None, maps()?));
                }
                let water = std::thread::Builder::new()
                    .name("terrain-water".into())
                    .spawn_scoped(scope, || {
                        geometry::water(&ground, bounds).map_err(|e| e.to_string())
                    })?;
                let geo = std::thread::Builder::new()
                    .name("terrain-mesh".into())
                    .spawn_scoped(scope, || geometry().map_err(|e| e.to_string()))?;
                edit_timing::step("surface");
                let surface = maps();
                edit_timing::step("worker_join");
                let mesh = water.join().map_err(|_| "water mesh worker panicked");
                let pages = geo.join().map_err(|_| "terrain mesh worker panicked");
                Ok((pages??, mesh??, surface?))
            })
        };
        let (geo, water_data, surface) = match prepared {
            Ok(s) => s,
            Err(e) => {
                if let Some(g) = next_grass {
                    g.release(&mut self.rt.meshes, &mut self.rt.materials)?;
                }
                return Err(e);
            }
        };
        edit_timing::step("register_meshes");
        let mut water_mesh = None;
        let mut next_rocks = None;
        let mut objects = self.rt.objects.clone();
        let mut probes = None;
        let mut groups = Vec::new();
        // Retain every old mesh handle and image until the complete new
        // set, including its indirect scene, has passed preparation.
        let prepare = (|| -> Result<()> {
            if rocks_changed {
                next_rocks = Some(self.rt.rocks.edited(
                    &mut self.rt.meshes,
                    ground.rocks.as_deref(),
                    rock_material,
                    false,
                )?);
            }
            water_mesh = if rebuild_water {
                water_data
                    .map(|data| self.rt.meshes.create(data))
                    .transpose()?
            } else {
                self.rt.water_mesh
            };
            for page in geo.pages {
                let object = objects
                    .get_mut(self.rt.indices[page.slot])
                    .ok_or("missing terrain mesh slot")?;
                object.mesh = self.rt.meshes.create(page.mesh)?;
                if page.slot == geometry::OUTCROP {
                    object.material = rock_material;
                }
            }
            if let Some(next) = &minerals {
                self.rt.maps.bind_minerals(
                    &mut self.rt.materials,
                    self.rt.outcrop.ok_or("missing editor mineral template")?,
                    next,
                )?;
            }
            if let Some(p) = &atlas {
                p.bind(&mut self.rt.materials, self.rt.handles, self.rt.outcrop)?;
            }
            surface.bind(&mut self.rt.materials, &self.rt.handles)?;
            let mut ready = SceneAssets::new(&mut self.rt.meshes, &mut self.rt.materials, &objects);
            next_rocks
                .as_ref()
                .unwrap_or(&self.rt.rocks)
                .register(&mut ready, grass);
            if let Some(mesh) = water_mesh {
                ready.preload_mesh(mesh);
            }
            edit_timing::step("prepare_scene");
            if let Some(rays) = geo.rays {
                // The probe volume prepares the complete scene with its passes.
                let (p, types) = TerrainRenderer::prepare_probes(renderer, ready, rays)?;
                probes = Some(p);
                groups = types;
            } else if self.rt.probes.is_some() {
                renderer.prepare_scene_with_passes(ready, |_| Ok(()))?;
            } else {
                renderer.prepare_scene(ready)?;
            }
            edit_timing::step("cut_camera");
            renderer.cut_camera(camera)?;
            // The case may have changed since the brush was released. Keep
            // the old scene available until the durable commit succeeds.
            publish()
        })();
        if let Err(error) = prepare {
            renderer.retire_probes(&mut probes)?;
            if minerals.is_some()
                && let Some(handle) = self.rt.outcrop
            {
                self.rt.maps.bind_minerals(
                    &mut self.rt.materials,
                    handle,
                    &self.rt.maps.minerals,
                )?;
            }
            if atlas.is_some() {
                self.rt.maps.restore_atlas(
                    &mut self.rt.materials,
                    self.rt.handles,
                    self.rt.outcrop,
                )?;
            }
            self.rt
                .maps
                .surface
                .bind(&mut self.rt.materials, &self.rt.handles)?;
            for (old, new) in self.rt.objects.iter().zip(&objects) {
                if old.mesh != new.mesh {
                    self.rt.meshes.remove(new.mesh)?;
                }
            }
            if rebuild_water && let Some(mesh) = water_mesh {
                self.rt.meshes.remove(mesh)?;
            }
            if let Some(set) = next_rocks {
                set.release(&mut self.rt.meshes)?;
            }
            if let Some(g) = next_grass {
                g.release(&mut self.rt.meshes, &mut self.rt.materials)?;
            }
            let mut ready = SceneAssets::new(
                &mut self.rt.meshes,
                &mut self.rt.materials,
                &self.rt.objects,
            );
            self.rt.rocks.register(&mut ready, &self.rt.grass);
            if let Some(mesh) = self.rt.water_mesh {
                ready.preload_mesh(mesh);
            }
            if let Some(old) = &self.rt.probes {
                old.restore_scene(renderer, ready)?;
            } else {
                renderer.prepare_scene_with_passes(ready, |_| Ok(()))?;
            }
            return Err(error);
        }
        edit_timing::step("retire");
        renderer.retire_probes(&mut self.rt.probes)?;
        for (old, new) in self.rt.objects.iter().zip(&objects) {
            if old.mesh != new.mesh {
                self.rt.meshes.remove(old.mesh)?;
            }
        }
        if rebuild_water && let Some(mesh) = self.rt.water_mesh {
            self.rt.meshes.remove(mesh)?;
        }
        if let Some((normals, uptake)) = mineral {
            self.rt.stone_normals = normals;
            self.rt.weather.uptake = uptake;
        }
        if let Some(g) = next_grass {
            std::mem::replace(&mut self.rt.grass, g)
                .release(&mut self.rt.meshes, &mut self.rt.materials)?;
        }
        edit_timing::step("install");
        if let Some(set) = next_rocks {
            std::mem::replace(&mut self.rt.rocks, set).release(&mut self.rt.meshes)?;
        }
        self.rt.water_mesh = water_mesh;
        self.rt.objects = objects;
        self.rt.probes = probes;
        self.rt.gi_groups = groups;
        if let Some(p) = atlas {
            self.rt.maps.commit_atlas(p);
        }
        if let Some(next) = minerals {
            self.rt.maps.minerals = next;
        }
        self.rt.maps.surface = surface;
        if new_models.is_some() {
            self.rt.models = new_models;
        }
        self.rt.cover = geo.cover;
        self.rt.weather.water = new_water;
        let old = std::mem::replace(&mut self.rt.ground, ground);
        let prior = self.cook.replace(cook).expect("editable terrain");
        if rebuild_water {
            self.previous_bed = Some((prior, old));
        }
        Ok(())
    }
}
