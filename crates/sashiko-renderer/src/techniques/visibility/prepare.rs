use super::*;

impl Prepared {
    pub(in crate::techniques) fn new(
        prep: &mut Preparation,
        config: &PbrConfig,
        limits: SceneLimits,
    ) -> Result<Self, GraphError> {
        const _: () = assert!(PAGE_RECORDS == 1024);
        let [width, height] = config.extent;
        let max_groups = limits.visibility_groups();
        let capacity = max_groups
            .saturating_add(usize::from(config.shader_assets.world))
            .max(1);
        if capacity > 0x3f_ffff || width > 65535 || height > 65535 {
            return Err(GraphError::invalid_input(
                "visibility group or screen address space exhausted",
            ));
        }
        let assets = &config.shader_assets;
        let planes = Planes::for_assets(assets);
        if planes.0 == 5
            && (assets.surfaces != 2
                || limits.max_lightmapped_draws > 0
                || !assets.material_templates().is_empty())
        {
            return Err(GraphError::invalid_input(
                "visibility QA requires standard AO surfaces without lightmaps",
            ));
        }
        let size = u64::from(width) * u64::from(height) * planes.stride();
        if size > u64::from(u32::MAX) {
            return Err(GraphError::invalid_input(
                "visibility pixel buffer exceeds 32-bit addressing",
            ));
        }
        let id_desc = ImageDesc::rg32_uint(width, height);
        let pixel_desc = BufferDesc { size };
        let table_bytes = capacity * abi::GROUP_BYTES as usize;
        prep.reserve_image(id_desc, 1)?;
        for desc in [
            pixel_desc,
            BufferDesc {
                size: table_bytes as u64,
            },
            BufferDesc {
                size: capacity as u64 * 12,
            },
            BufferDesc { size: 16 },
        ] {
            prep.reserve_buffer(desc, 1)?;
        }
        let classify = Classification::new(assets, planes)?;
        for (name, kernel) in [
            (abi::COUNT, &classify.count),
            (abi::SCAN, &classify.prefix),
            (abi::SCATTER, &classify.scatter),
            (abi::RESOLVE, &classify.resolve),
        ] {
            prep.reserve_dispatch(name, kernel)?;
        }
        let tier = InstanceTier::for_limit(limits.max_transforms)?;
        let mut ids = HashMap::new();
        let mut shading = HashMap::new();
        let mut raster = Vec::new();
        let mut compute = Vec::new();
        let cover = if assets.world {
            let cover = abi::Cover::new(assets, planes)?;
            raster.push(RasterPipelineRequest {
                program: cover.coverage.clone(),
                sample_count: SampleCount::X1,
            });
            compute.push(cover.shading.clone());
            Some(cover)
        } else {
            None
        };
        let mut max_id = 0;
        let mut max_shade = 0;
        for t in std::iter::once(None).chain(
            assets
                .material_templates()
                .iter()
                .filter(|t| t.coverage().mode != sashiko_material::AlphaMode::Blend)
                .map(Some),
        ) {
            let key = t.map(RasterMaterialKey::from);
            if ids.contains_key(&(key, false)) {
                continue;
            }
            for model in std::iter::once(None).chain(tier.map(Some)) {
                let base = model.map_or_else(pbr::world_id_program, pbr::model_id_program);
                let program = if let Some(t) = t {
                    assets.material_program(t, base, crate::material::MaterialPass::Coverage)?
                } else {
                    assets.resolve(base)?
                };
                max_id = max_id.max(program.bindings().len());
                raster.push(RasterPipelineRequest {
                    program: program.clone(),
                    sample_count: SampleCount::X1,
                });
                ids.insert((key, model.is_some()), program);
            }
            // Stride is supplied in the group table. Both input layouts
            // share a single compute program for the same shader.
            let key = key.map(|k| k.shader);
            for variant in Variant::variants(limits) {
                if shading.contains_key(&(key, variant)) {
                    continue;
                }
                let program = abi::shade(assets, planes, variant, t)?;
                max_shade = max_shade.max(program.bindings().len());
                compute.push(program.clone());
                shading.insert((key, variant), program);
            }
        }
        // Original Forward reservations cover overlays and postprocess.
        // One ID command and at most one dispatch per page-split draw.
        let bindings = capacity * (max_id + max_shade);
        prep.add_requirements(
            GraphRequirements {
                resources: 5,
                passes: capacity + 3,
                compute_dispatches: capacity,
                indirect_only_passes: capacity,
                accesses: bindings + capacity * 3 + limits.max_draws * 2 + 6,
                draws: limits.max_draws,
                raster_constant_words: limits.max_draws * 2,
                bindings,
                attachments: 2,
                name_bytes: capacity * abi::SHADE.len() + 256,
                upload_bytes: table_bytes + 16,
                ..Default::default()
            },
            WorkingSet {
                raster: &raster,
                compute: &compute,
                ..Default::default()
            },
        )?;
        Ok(Self {
            ids,
            shading,
            classify,
            cover,
            id_desc,
            pixel_desc,
            capacity: capacity as u32,
            max_groups,
            table: vec![0; table_bytes],
            lookup: HashMap::with_capacity(capacity),
            groups: Vec::with_capacity(capacity),
            commands: Vec::with_capacity(limits.max_draws),
        })
    }
}
