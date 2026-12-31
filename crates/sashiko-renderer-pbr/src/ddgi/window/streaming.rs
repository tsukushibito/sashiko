//! Fixed hit-record ranges. Build geometry and upload the matching
//! reflectance records on one graph. A failed submission cannot publish
//! a new table paired with the preceding acceleration structure.
use super::*;
use crate::{
    acceleration::{AccelerationStructureManager, RayTracingSceneView},
    core::runtime::FrameId,
    mesh::Meshes,
};

impl WindowProbes {
    /// The placement seed is independent of the fixed hit-record arena.
    /// Supply a complete, accepted view and the whole initial arena.
    /// Subsequent updates keep this allocation and its wet groups.
    pub fn prepare_streamed(
        renderer: &mut WindowRenderer,
        assets: SceneAssets<'_>,
        tracking: DdgiTracking,
        view: &RayTracingSceneView,
        seed: &[[[f32; 3]; 3]],
        materials: &[u8],
        wet: Option<WetLayout<'_>>,
    ) -> Result<Self> {
        if !view.submitted() || wet.is_some() && !tracking.regional() {
            return Err("DDGI needs an accepted view and compatible wet layout".into());
        }
        let scene = view.binding();
        let count = scene.primitive_count().get() as usize;
        if count.checked_mul(32) != Some(materials.len()) {
            return Err("DDGI stream record count".into());
        }
        let placement = DdgiPlacement::tracked(tracking, seed)?;
        let wet = wet.map(|w| SurfaceMap::new(w, count)).transpose()?;
        let mut profile =
            super::super::Profile::new(super::super::Backend::Hardware(&scene), &placement, 1)?;
        if let Some(w) = &wet {
            profile.wet_bytes = w.size();
        }
        let plan = PreparedDdgi::from_profile(profile, &placement)?;
        Self::install(
            renderer,
            assets,
            WindowProbeSchedule::progressive(tracking),
            placement,
            materials,
            wet,
            plan,
        )
    }

    /// Complete one bounded change, including its TLAS and surface patches.
    /// Each offset counts triangle records, each record is 32 bytes. The
    /// caller must fit all modified meshes within one build budget, collect
    /// the receipt on this window's transfer queue and retire it through
    /// the manager before staging the next change.
    pub fn submit_replacement(
        &mut self,
        renderer: &mut WindowRenderer,
        manager: &mut AccelerationStructureManager,
        meshes: &Meshes,
        eye: [f32; 3],
        records: &[(u32, &[u8])],
    ) -> Result<FrameId> {
        for (i, &(offset, data)) in records.iter().enumerate() {
            let a = u64::from(offset) * 32;
            let b = a
                .checked_add(data.len() as u64)
                .ok_or("surface record overflow")?;
            if data.is_empty()
                || !data.len().is_multiple_of(32)
                || b > self.sizes[0]
                || records[..i].iter().any(|&(n, v)| {
                    let p = u64::from(n) * 32;
                    a < p + v.len() as u64 && p < b
                })
            {
                return Err("invalid or overlapping DDGI surface ranges".into());
            }
        }
        let buffer = renderer.runtime_info().refresh_buffer(self.persistent[0])?;
        let mut queue = renderer.transfer_queue()?;
        let mut graph = queue.begin()?;
        let world = graph.import_buffer(NAMES[0], &buffer)?;
        for &(offset, data) in records {
            graph.upload_non_index_buffer(
                "streamed DDGI surfaces",
                world,
                u64::from(offset) * 32,
                data,
            )?;
        }
        graph.export_buffer(world)?;
        let view = manager.record(&mut graph, meshes.streams(), eye)?;
        let issued = (|| -> Result<_> {
            if !manager.built_replacement() {
                return Err("DDGI update exceeds build budget or has no changes".into());
            }
            let view = view.ok_or("missing DDGI scene")?;
            if u64::from(view.binding().primitive_count().get()) * 32 != self.sizes[0] {
                return Err("DDGI hit-record layout changed".into());
            }
            let plan = graph.compile()?;
            Ok(queue.submit(&plan)?)
        })();
        let receipt = match issued {
            Ok(receipt) => receipt,
            Err(e) => {
                manager.cancel();
                return Err(e);
            }
        };
        manager.accept(&receipt)?;
        let scene = manager.current().expect("accepted replacement").binding();
        self.plan.set_scene(&scene)?;
        Ok(receipt.id())
    }
}
