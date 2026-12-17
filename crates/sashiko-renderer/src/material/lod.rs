//! Pairing is established at registration. Changing a revision breaks the
//! association before it can be observed by shadow history.
use super::{AlphaMode, GraphError, MaterialTexture, PbrMaterial};
use super::{MaterialHandle, MaterialInstance, Materials};
use sashiko_material::MaterialLods;

struct ResolvedLods {
    full: PbrMaterial,
    distant: Option<PbrMaterial>,
    share_coverage: bool,
}

impl ResolvedLods {
    fn new(levels: &MaterialLods, maps: &[MaterialTexture]) -> Result<Self, GraphError> {
        let full = PbrMaterial::from_template(levels.full(), maps)?;
        let Some(template) = levels.distant() else {
            return Ok(Self {
                full,
                distant: None,
                share_coverage: false,
            });
        };
        let subset: Vec<_> = levels
            .distant_maps()
            .iter()
            .map(|&i| maps[i].clone())
            .collect();
        let distant = PbrMaterial::from_template(template, &subset)?;
        // The compiler guarantees identical coverage inputs and no mutable
        // parameters. For masks also keep the same shader family.
        let share_coverage = full.mode.alpha() == AlphaMode::Opaque
            || (full.graph_instance().is_some() == distant.graph_instance().is_some()
                && levels.full().coverage_key() == template.coverage_key());
        Ok(Self {
            full,
            distant: Some(distant),
            share_coverage,
        })
    }
}

impl Materials {
    fn share_coverage(&mut self, full: MaterialHandle, distant: MaterialHandle) {
        let id = MaterialHandle::fresh();
        for h in [full, distant] {
            self.revisions
                .get_mut(&h)
                .expect("registered material")
                .lod_caster = Some(id);
        }
    }

    /// Bind a validated pair from one ordered full set of images. Geometry
    /// can keep its cached shadows when only the lighting program changes.
    pub fn create_lods(
        &mut self,
        levels: &MaterialLods,
        maps: &[MaterialTexture],
    ) -> Result<(MaterialHandle, Option<MaterialHandle>), GraphError> {
        let pair = ResolvedLods::new(levels, maps)?;
        let full = self.create_resident_pbr(pair.full);
        let distant = pair.distant.map(|p| self.create_resident_pbr(p));
        if let Some(far) = distant
            && pair.share_coverage
        {
            self.share_coverage(full, far);
        }
        Ok((full, distant))
    }

    /// Publish both levels to existing PBR handles after checking all inputs.
    pub fn update_lods(
        &mut self,
        full: MaterialHandle,
        distant: Option<MaterialHandle>,
        levels: &MaterialLods,
        maps: &[MaterialTexture],
    ) -> Result<(), GraphError> {
        if distant == Some(full) || distant.is_some() != levels.distant().is_some() {
            return Err(GraphError::invalid_input(
                "expected one distinct handle per material LOD",
            ));
        }
        for h in std::iter::once(full).chain(distant) {
            if !matches!(self.get(h)?, MaterialInstance::Pbr(_)) {
                return Err(GraphError::invalid_input("expected PBR material"));
            }
        }
        let pair = ResolvedLods::new(levels, maps)?;
        self.update_resident_pbr(full, pair.full)?;
        if let Some((far, material)) = distant.zip(pair.distant) {
            self.update_resident_pbr(far, material)?;
            if pair.share_coverage {
                self.share_coverage(full, far);
            }
        }
        Ok(())
    }
}
