//! Collision is authoritative. Dense ground cover can arrive later or be discarded.
use super::*;
use sashiko::regions::{RegionLoader, Regions, Request};
use sashiko_renderer::{
    CapacityRecovery,
    core::graph::BufferDesc,
    passes::pbr::{MATERIAL_BYTES, VERTEX_BYTES},
    pipeline::{AssetCandidate, RetireAssets, UploadBudget},
};

const CELLS: usize = 9;
pub(super) const SLOTS: usize = (CELLS + 1) * 3;
type Patch = [RenderObject; 3];
type Decoded = std::result::Result<[MeshData; 3], String>;

/// Exact vertex/index classes for the two cooked layers, plus one transfer slot.
pub(super) fn buffers() -> Vec<BufferDesc> {
    let mut buffers = vec![
        BufferDesc {
            size: MATERIAL_BYTES as u64
        };
        2
    ];
    for _ in 0..=CELLS {
        for (v, i) in [
            (TUFTS * 18, TUFTS * 18),
            (CLUSTERS * 42, CLUSTERS * 108),
            (CLUSTERS * 36, CLUSTERS * 36),
        ] {
            buffers.push(BufferDesc {
                size: (v * VERTEX_BYTES) as u64,
            });
            buffers.push(BufferDesc {
                size: (i * 4) as u64,
            });
        }
    }
    buffers
}

struct Transfer {
    request: Request,
    patch: Patch,
    candidate: AssetCandidate,
}

pub(super) struct Cover {
    io: RegionLoader<Decoded>,
    cells: Regions<Option<Patch>>,
    transfer: Option<Transfer>,
    paints: [MaterialHandle; 3],
    collect: bool,
    #[cfg(feature = "capture")]
    counts: [usize; 5],
}

impl Cover {
    pub(super) fn open(lib: &mut Library, folder: &Path) -> Result<Self> {
        let root = folder.to_owned();
        let grass = lib.paint("", [0.26, 0.32, 0.074], 0.)?;
        let petals = lib.paint("", [0.98, 0.32, 0.018], 1500.)?;
        Ok(Self {
            io: RegionLoader::new(2.try_into()?, move |r| {
                let i = (r.z * 5 + r.x) as usize;
                vegetation(&root, i).map_err(|e| format!("meadow-{i:02}.tile: {e}"))
            })?,
            cells: Regions::new(CELLS),
            paints: [grass, petals, grass],
            transfer: None,
            collect: false,
            #[cfg(feature = "capture")]
            counts: [0; 5],
        })
    }

    pub(super) fn prepare(&self, assets: &mut SceneAssets<'_>) {
        assets.reserve_streaming_slots(SLOTS + (MAX_PLACEMENTS + 1) * 3);
        for (_, patch) in self.cells.resident() {
            if let Some(patch) = patch {
                for object in patch {
                    assets.add_object(*object);
                }
            }
        }
    }

    fn unload(
        &mut self,
        request: Request,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        if self.cells.cancel(request) {
            if self.transfer.as_ref().is_some_and(|t| t.request == request) {
                let mut t = self.transfer.take().unwrap();
                renderer.cancel_candidate(
                    &mut t.candidate,
                    &mut lib.meshes,
                    &mut lib.materials,
                    RetireAssets {
                        meshes: &t.patch.map(|o| o.mesh),
                        ..Default::default()
                    },
                )?;
                self.collect = true;
            }
            #[cfg(feature = "capture")]
            {
                self.counts[2] += 1;
            }
        } else if let Some(patch) = self.cells.retire(request).unwrap() {
            let mut empty = AssetCandidate::new(&lib.meshes, &lib.materials, &[])?;
            renderer.commit_candidate(
                &mut empty,
                &mut lib.meshes,
                &mut lib.materials,
                RetireAssets {
                    pairs: &patch.map(|o| (o.mesh, o.material)),
                    meshes: &patch.map(|o| o.mesh),
                    materials: &[],
                },
            )?;
            self.collect = true;
            #[cfg(feature = "capture")]
            {
                self.counts[1] += 1;
            }
        }
        Ok(())
    }

    pub(super) fn update(
        &mut self,
        g: &Game,
        focus: Vec3,
        lib: &mut Library,
        renderer: &mut WindowRenderer,
    ) -> Result<()> {
        let here = id(focus);
        let old = self
            .cells
            .requests()
            .find(|r| !here.neighbors_or_same(r.region()));
        if let Some(r) = old {
            return self.unload(r, lib, renderer);
        }
        for region in here.neighborhood().filter(|&r| in_bounds(r)) {
            if self.io.available() == 0 {
                break;
            }
            if self.cells.requests().any(|r| r.region() == region) {
                continue;
            }
            let request = self.cells.request(region).expect("at most nine neighbors");
            if !self.io.try_start(request)? {
                self.cells.cancel(request);
                break;
            }
        }
        if self.collect {
            if renderer.collect_assets(&mut lib.meshes, &mut lib.materials)? != 0 {
                return Ok(());
            }
            self.collect = false;
        }
        if self.transfer.is_none() {
            let Some((request, result)) = self.io.try_finish()? else {
                return Ok(());
            };
            if !self.cells.loading(request) {
                return Ok(());
            }
            let [grass, flowers, stems] = match result {
                Ok(meshes) => meshes,
                Err(e) => {
                    // Retain the coarse terrain. Retry on the next visit to this region.
                    eprintln!("{e}");
                    #[cfg(feature = "capture")]
                    {
                        self.counts[4] += 1;
                    }
                    self.cells
                        .publish(request, g.clock, || Ok::<_, ()>(None))
                        .unwrap();
                    return Ok(());
                }
            };
            let mut object = |data, mat| -> Result<RenderObject> {
                Ok(lib.shape(data, mat)?.object(Transform::IDENTITY))
            };
            let patch = [
                object(grass, self.paints[0])?,
                object(flowers, self.paints[1])?,
                object(stems, self.paints[2])?,
            ];
            self.transfer = Some(Transfer {
                request,
                patch,
                candidate: AssetCandidate::new(&lib.meshes, &lib.materials, &patch)?,
            });
        }
        let t = self.transfer.as_mut().unwrap();
        match renderer.poll_candidate(
            &mut t.candidate,
            &mut lib.meshes,
            &mut lib.materials,
            UploadBudget {
                bytes: 1024 * 1024,
                submissions: 1,
            },
        ) {
            Ok(poll) if poll.is_pending() => return Ok(()),
            Err(e)
                if e.capacity().is_some_and(|c| {
                    matches!(
                        c.recovery(),
                        CapacityRecovery::Poll
                            | CapacityRecovery::ReleaseResults
                            | CapacityRecovery::ReleaseOwners
                    )
                }) =>
            {
                return Ok(());
            }
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        renderer.commit_candidate(
            &mut t.candidate,
            &mut lib.meshes,
            &mut lib.materials,
            RetireAssets::default(),
        )?;
        self.cells
            .publish(t.request, g.clock, || Ok::<_, ()>(Some(t.patch)))
            .unwrap();
        self.transfer = None;
        #[cfg(feature = "capture")]
        {
            self.counts[0] += 1;
            self.counts[3] = self.counts[3].max(self.cells.resident().count());
        }
        Ok(())
    }

    #[cfg(feature = "editor")]
    pub(super) fn inspect(&self, e: &mut super::super::editor::Editor) {
        e.ready =
            std::array::from_fn(|i| self.cells.active(cell(i)).is_some_and(|(p, _)| p.is_some()));
        e.loading = self
            .cells
            .requests()
            .filter(|&r| self.cells.loading(r))
            .count();
    }
    pub(super) fn draw(&self, g: &Game, focus: Vec3, high: bool, visible: &mut Vec<RenderObject>) {
        for (r, patch) in self.cells.resident() {
            let Some(patch) = patch else { continue };
            let cell = r.region();
            if !g.world.active(cell) {
                continue;
            }
            let x = (cell.x - 2) as f32 * 100.;
            let z = (cell.z - 2) as f32 * 100.;
            let distance = (focus - at([x, z])).length();
            let scale = if high { 1.45 } else { 1. };
            if distance < 115. * scale {
                visible.push(patch[0]);
            }
            if distance < 105. * scale {
                visible.extend_from_slice(&patch[1..]);
            }
        }
    }

    #[cfg(feature = "capture")]
    pub(super) fn report(&self) {
        let [installed, retired, cancelled, peak, errors] = self.counts;
        println!(
            "meadows installed={installed} retired={retired} cancelled={cancelled} peak={peak} errors={errors}"
        );
    }
}
