#[cfg(test)]
mod tests {
    use super::super::*;
    use sashiko::environment::sky::Atlas;
    use sashiko::landscape::render::textures::*;

    #[test]
    fn moon_lights_the_river_without_raising_camera_exposure() -> Result<()> {
        let sky = ravine_sky(true)?;
        let control = ravine_sky(false)?;
        let env = lab::timeline(false)?;
        let at = |minute| {
            let mut t = lab::instant(0, 0);
            t.solar = minute * 60u64 * sashiko::environment::SECOND;
            env.snapshot(t)
        };
        for minute in [390u64, 585, 720, 990, 1020] {
            let sample = at(minute);
            let a = sky.at(&sample);
            let b = control.at(&sample);
            assert!(a.moons[0].direction.y() < 0.);
            assert_eq!(a.direct_lux, b.direct_lux);
            assert_eq!(a.sky_lux, b.sky_lux);
            assert_eq!(a.light_direction, b.light_direction);
            assert_eq!(capture::survey_ev(&a), capture::survey_ev(&b));
        }
        for minute in [1260u64, 1320] {
            let sample = at(minute);
            let a = sky.at(&sample);
            let b = control.at(&sample);
            assert_eq!(a.moons[0].illuminated, 1.);
            assert_eq!(a.light_direction, a.moons[0].direction);
            assert_eq!(b.direct_lux, 0.);
            assert!(a.sky_lux > b.sky_lux && a.star_gain > 0.);
            assert!((0.05..0.1).contains(&(a.direct_lux * a.light_direction.y())));
            assert_eq!(capture::survey_ev(&a), MAX_EXPOSURE_EV);
            assert_eq!(capture::survey_ev(&b), MAX_EXPOSURE_EV);
        }
        Ok(())
    }

    #[test]
    fn apparent_full_moon_and_terrain_light_have_matching_flux() -> Result<()> {
        let sky = ravine_sky(true)?;
        let moon = &sky.settings().moons[0];
        assert_eq!(moon.angular_diameter_deg, 0.52);
        // Integrate the disc on a perpendicular receiver before atmospheric
        // transfer and filtering. Texture and cosine match the full-phase
        // branch in celestial.hlsli. The projected solid angle is
        // dx dy / (1 + x² + y²)² on the tangent plane.
        let atlas = sky.atlas();
        let radius = (f64::from(moon.angular_diameter_deg).to_radians() * 0.5).tan();
        let side = 512usize;
        let step = 2. / side as f64;
        let mut integral = 0.;
        for y in 0..side {
            for x in 0..side {
                let u = (x as f64 + 0.5) * step - 1.;
                let v = (y as f64 + 0.5) * step - 1.;
                let r2 = u * u + v * v;
                if r2 < 1. {
                    let texel = ((1536 + y) * Atlas::EXTENT[0] as usize + x) * 4;
                    let albedo = f64::from(atlas.0[texel]) / 255.;
                    integral += albedo * (1. - r2).sqrt() / (1. + radius * radius * r2).powi(2);
                }
            }
        }
        let [r, g, b] = moon.color;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let lux = integral * (step * radius).powi(2) * f64::from(y * moon.luminance);
        assert!(
            (lux / f64::from(moon.full_moon_lux) - 1.).abs() < 0.01,
            "{lux} lx"
        );
        Ok(())
    }

    #[test]
    fn incremental_bake_matches_fresh_banks_ruts_and_paint_across_tiles() -> Result<()> {
        let stone = Texture {
            desc: color(),
            data: (0..ROCK_SIZE * ROCK_SIZE * 4)
                .map(|i| (i.wrapping_mul(331) ^ (i >> 11)) as u8)
                .collect(),
        };
        let original = TerrainCook::new(lab::ravine())?;
        let base = original.detail(lab::FACE_BUDGET)?;
        let mut initial = Baked::new(base.base().grid())?;
        initial.fill(
            &lab::Habitat::new(
                &base,
                original.hydrology().unwrap(),
                &original.document().palette,
            ),
            &base,
            &stone,
            None,
        )?;
        // All five communities should actually occur in the unpainted ravine.
        let mut counts = [0; 5];
        let w = base.base().grid().dimensions()[0];
        for (i, site) in initial.sites.iter().enumerate() {
            assert!(site.0.iter().all(|w| *w >= 0.) && site.0.iter().sum::<f32>() <= 1.00001);
            if base.base().vertex([i % w, i / w]).river_depth > 0. {
                assert_eq!(site.0, [0.; 5]);
            }
            for (w, count) in site.0.into_iter().zip(&mut counts) {
                *count += usize::from(w > 0.25);
            }
        }
        assert!(counts.iter().all(|n| *n > 32), "{counts:?}");
        let mut incremental = initial.clone();
        let mut runtime = lab::prepare(&original)?;
        let mut previous = original.detail(lab::FACE_BUDGET)?;
        let mut edited = original.clone();
        for (brush, start, end) in [
            (lab::Brush::Raise, [-7.35, 0.], [-6.65, 0.]),
            (lab::Brush::Road, [-9., -4.], [-7., 4.]),
            (lab::Brush::River, [-2., -12.], [3., -8.]),
            (lab::Brush::Rock, [-9., -1.5], [-7., 1.5]),
            (lab::Brush::Grass, [-7., -1.5], [-7., 1.5]),
        ] {
            let op = brush.draw(&edited, 3, &[start, end], 1.8, 0.42)?;
            let update = edited.apply(&[op])?.cooked;
            update.prepared_after(&edited)?;
            edited = update;
            let clean = TerrainCook::new(edited.document().clone())?;
            let reference = lab::prepare(&clean)?;
            let next = reference.detail;
            let delta = next.changes_from(&previous);
            assert!(delta.shading.len() >= 2);
            if brush == lab::Brush::Rock {
                assert!(delta.collision.is_empty());
            }
            let (ground, changes) = lab::rebuild(&runtime, &edited)?;
            for id in next.base().grid().tiles() {
                assert!(ground.detail.tile(id) == next.tile(id));
            }
            assert!(ground.pools.encode() == reference.pools.encode());
            incremental.update(&runtime.detail, &ground, &stone, &changes)?;
            runtime = ground;
            let mut fresh = initial.clone();
            fresh.fill(
                &lab::Habitat::new(
                    &next,
                    edited.hydrology().unwrap(),
                    &edited.document().palette,
                ),
                &next,
                &stone,
                None,
            )?;
            assert_eq!(fresh.sites, incremental.sites);
            if brush != lab::Brush::Raise {
                assert!(fresh.cover != initial.cover);
            }
            assert!(incremental.cover == fresh.cover);
            assert!(incremental.habitat == fresh.habitat && incremental.extra == fresh.extra);
            assert!(incremental.color == fresh.color);
            assert!(incremental.horizon == fresh.horizon);
            assert!(incremental.chart == fresh.chart);
            assert!(incremental.bank == fresh.bank);
            previous = next;
        }
        incremental.fill(
            &lab::Habitat::new(
                &base,
                original.hydrology().unwrap(),
                &original.document().palette,
            ),
            &base,
            &stone,
            Some(&base.changes_from(&previous)),
        )?;
        assert!(incremental.cover == initial.cover);
        assert!(incremental.color == initial.color);
        assert!(incremental.habitat == initial.habitat && incremental.extra == initial.extra);
        assert!(incremental.horizon == initial.horizon);
        assert!(incremental.chart == initial.chart);
        assert!(incremental.bank == initial.bank);
        Ok(())
    }

    #[test]
    fn paged_ground_preserves_the_substrate_and_dynamic_inputs() -> Result<()> {
        let graphs = ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json"))?;
        assert!(graphs["boulder"].paged_ground().is_none());
        let direct = graphs["ground"].compile()?;
        let paged = graphs["ground"].paged_ground().unwrap();
        assert!(paged.paged_ground().is_none());
        let paged = paged.compile()?;
        assert_ne!(direct.shader_key(), paged.shader_key());
        assert_eq!(paged.normal_uv_set(), Some(1));
        assert_eq!(paged.maps().len(), 11);
        assert_eq!(paged.coverage_key(), direct.coverage_key());
        for map in direct.maps() {
            let name = &map.texture.image;
            let keep = !matches!(name.as_str(), "sward" | "sward_relief");
            assert_eq!(
                paged.maps().iter().any(|m| m.texture.image == *name),
                keep,
                "{name}"
            );
        }
        let ir::Operation::GroundPages {
            pages,
            linear_bed_normals: true,
            weights,
            extra,
            water,
            ..
        } = paged.operations().last().unwrap()
        else {
            panic!("expected ground pages")
        };
        let names =
            [*pages, *weights, *extra, *water].map(|i| paged.maps()[i].texture.image.as_str());
        assert_eq!(
            names,
            ["habitat_pages", "habitat", "habitat_extra", "water"]
        );
        Ok(())
    }

    #[test]
    fn compact_ground_reuses_bed_samples_without_binding_the_tile_pool() -> Result<()> {
        let graphs = ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json"))?;
        assert!(graphs["boulder"].compact_ground().is_none());
        let graph = &graphs["ground"];
        let t = graph.compact_ground().unwrap().compile()?;
        assert_eq!(t.maps().len(), 9);
        assert_eq!(t.normal_uv_set(), Some(1));
        assert_eq!(t.coverage_key(), graph.compile()?.coverage_key());
        assert!(t.maps().iter().all(|m| !matches!(
            m.texture.image.as_str(),
            "habitat" | "habitat_extra" | "habitat_extra_packed"
        )));
        let ir::Operation::GroundPages {
            pages,
            near: None,
            linear_bed_normals: true,
            compact_site: true,
            weights,
            extra,
            water,
            ..
        } = *t.operations().last().unwrap()
        else {
            panic!("expected compact ground pages");
        };
        assert_eq!(
            [pages, weights, extra, water].map(|i| t.maps()[i].texture.image.as_str()),
            ["habitat_pages", "cover", "tint", "water"]
        );
        assert_eq!(t.maps()[weights].kind, ir::SampleKind::Linear);
        assert_eq!(t.maps()[extra].kind, ir::SampleKind::Srgb);
        Ok(())
    }

    #[test]
    fn hybrid_shares_site_grid_but_retains_the_source_atlases() -> Result<()> {
        let graphs = ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json"))?;
        let graph = &graphs["ground"];
        assert!(graphs["boulder"].hybrid_ground().is_none());
        let t = graph.hybrid_ground().unwrap().compile()?;
        assert_eq!(t.maps().len(), ir::MAX_MATERIAL_MAPS);
        assert_eq!(t.normal_uv_set(), Some(1));
        assert_eq!(t.coverage_key(), graph.compile()?.coverage_key());
        assert_ne!(
            t.shader_key(),
            graph.paged_ground().unwrap().compile()?.shader_key()
        );
        let ir::Operation::GroundPages {
            pages,
            near: Some([color, relief]),
            linear_bed_normals: false,
            weights,
            extra,
            water,
            ..
        } = *t.operations().last().unwrap()
        else {
            panic!("expected hybrid pages");
        };
        assert_eq!(
            [pages, color, relief, weights, extra, water]
                .map(|i| t.maps()[i].texture.image.as_str()),
            [
                "habitat_pages",
                "sward",
                "sward_relief",
                "cover",
                "habitat_extra_packed",
                "water"
            ]
        );
        Ok(())
    }

    #[test]
    fn buried_rock_reuses_the_existing_gravel_chart() -> Result<()> {
        let graphs = ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json"))?;
        let soil = graphs["ground"].compile()?;
        let stone = graphs["outcrop"].compile()?;
        assert_eq!(stone.maps().len(), 6);
        assert_eq!(stone.normal_uv_set(), Some(1));
        for key in ["gravel", "gravel_n", "relief"] {
            let expected = soil.maps().iter().find(|m| m.texture.image == key).unwrap();
            let actual = stone
                .maps()
                .iter()
                .find(|m| m.texture.image == key)
                .unwrap();
            assert_eq!(expected.texture, actual.texture);
            assert_eq!(actual.texture.uv.set, 1);
        }
        Ok(())
    }

    #[test]
    fn wet_and_dry_ground_share_the_same_five_grain_samples() {
        let graphs =
            ir::MaterialGraph::named_from_json(include_bytes!("../../materials.json")).unwrap();
        let template = graphs["ground"].compile().unwrap();
        assert_eq!(template.maps().len(), 12);
        for (name, set) in [
            ("sward", 1),
            ("sward_relief", 1),
            ("habitat", 0),
            ("habitat_extra", 0),
            ("water", 0),
        ] {
            assert_eq!(
                template
                    .maps()
                    .iter()
                    .filter(|m| m.texture.image == name && m.texture.uv.set == set)
                    .count(),
                1
            );
        }
        assert!(!graphs.contains_key("grass"));
        let mut grain = Vec::new();
        for binding in template.maps() {
            let m = &binding.texture;
            if matches!(
                m.image.as_str(),
                "soil" | "soil_n" | "gravel" | "gravel_n" | "relief"
            ) {
                assert_eq!(m.uv.set, 1);
                grain.push(m.uv);
            }
        }
        assert_eq!(grain.len(), 5);
        assert!(grain.iter().all(|uv| *uv == grain[0]));
        assert!(!graphs.contains_key("river") && !graphs.contains_key("pool"));
    }
}

#[test]
fn reviewed_materials_match_the_runtime() {
    assert_eq!(
        include_str!("../../materials.sha256")
            .lines()
            .collect::<Vec<_>>(),
        include_str!("../../../../../crates/sashiko/src/landscape/render/materials.sha256")
            .lines()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        include_str!("../../materials.json")
            .lines()
            .collect::<Vec<_>>(),
        include_str!("../../../../../crates/sashiko/src/landscape/render/materials.json")
            .lines()
            .collect::<Vec<_>>()
    );
}
