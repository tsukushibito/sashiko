use super::*;

impl Valley {
    pub(in super::super) fn landmarks(&self, scene: &mut TerrainLayout, stock: &[Stock<'_>]) {
        // Two of the old trees are on the new floodplain. Move them up
        // to the nearest bank. Keep every tree on the granite skyline.
        for p in &mut scene.plants {
            match p.xz {
                [62., 20.] => p.xz = [50., 20.],
                [51., 44.] => p.xz = [28., 45.],
                _ => {}
            }
        }
        let pine = scene.plants[0].clone();
        for (i, [x, z, s]) in [
            [94., -44., 0.96],
            [160., -74., 1.08],
            [243., -113., 0.82],
            [-2., 61., 0.72],
            [-93., 120., 0.83],
            [-154., 216., 0.89],
            [102., -193., 1.16],
            [107., -202., 1.09],
            [114., -204., 0.77],
            [113., -227., 1.14],
            [124., -239., 0.93],
            [148., -213., 1.03],
            [158., -217., 0.92],
            [79., -206., 0.91],
            [69., -202., 0.92],
        ]
        .into_iter()
        .enumerate()
        {
            scene.plants.push(Plant {
                id: 200 + i as u64,
                xz: [x, z],
                scale: s,
                yaw: i as f32 * 2.14,
                ..pine.clone()
            });
        }
        // Tall open-grown oaks mark the crossing. The uphill and downstream
        // banks have smaller groups with a clear gap around the track.
        for (i, [x, z, s]) in [
            [52., 5., 1.19],
            [47., -6., 1.06],
            [55., -4.2, 0.98],
            [79., 17., 0.78],
            [89., -16., 1.05],
            [118., -55., 1.12],
            [141., -26., 1.07],
            [20., 68., 0.73],
            [-5., 108., 1.1],
            [-71., 208., 0.84],
            [-170., 242., 1.09],
        ]
        .into_iter()
        .enumerate()
        {
            let oak = &stock[0];
            let asset = oak.variants[0].to_owned();
            scene
                .woodland
                .insert(asset.clone(), oak.material.to_owned());
            scene.plants.push(Plant {
                id: 300 + i as u64,
                asset,
                trunk: oak.trunk,
                xz: [x, z],
                scale: s,
                yaw: i as f32 * 1.77,
            });
        }
    }

    // Keep the original dense forest on the near slopes. Across the valley
    // the larger, more widely spaced crowns are from the same nursery.
    pub(in super::super) fn inner(&self, [x, z]: [f32; 2]) -> bool {
        ((x - 31.) / 239.).hypot((z + 64.) / 211.) < 1.
    }

    pub(in super::super) fn woodland(
        &self,
        scene: &mut TerrainLayout,
        surface: &TerrainSnapshot,
        stock: &[Stock<'_>],
    ) -> Result<()> {
        let mut stream = self.stream.clone();
        stream.radius = 9.4;
        let roads: Vec<_> = self
            .lanes
            .iter()
            .chain(&self.forks)
            .chain([&self.trail])
            .cloned()
            .map(|mut r| {
                r.radius += 1.92;
                r
            })
            .collect();
        // Keep the lower part of each slip visible through the canopy.
        // Trees on the divide still meet overhead near the source.
        let scars: Vec<_> = drainage::WASHES
            .iter()
            .map(|run| GrassStroke {
                path: path(&run[1..], 1., 0.).polyline().collect(),
                radius: if run[0][0] < 100. { 6.8 } else { 4.9 },
                paint: GrassPaint::Exclude(true),
            })
            .collect();
        let summer_bank = GrassStroke {
            path: vec![
                [102., 27.],
                [82., 17.],
                [87., -18.],
                [125., -42.],
                [177., -55.],
                [204., -65.],
            ],
            radius: 23.,
            paint: GrassPaint::Exclude(true),
        };
        let open = |[x, z]: [f32; 2]| {
            let toe = ((x + 3.) / 59.).hypot((z - 43.) / 50.);
            let fields = ((x + 88. + (z - 220.) * 0.41) / 88.).hypot((z - 221.) / 126.);
            let verge = 1. + 0.052 * (x * 0.15 + z * 0.08).sin() + 0.035 * (z * 0.19).sin();
            let saddle = ((x + 28.) / 42.).hypot((z - 100.) / 45.);
            toe < verge
                || climb::exposed([x, z])
                || scars.iter().any(|cut| cut.touches([x, z]))
                || fields < verge
                || saddle < verge
                || summer_bank.touches([x, z])
                || SUMMITS
                    .iter()
                    .any(|[a, b]| ((x - a - 3.) / 22.).hypot((z - b + 7.) / 24.) < verge)
                || FARMS.iter().any(|&[a, b, _, _]| (x - a).hypot(z - b) < 12.)
                || roads.iter().any(|r| r.touches([x, z]))
                || stream.touches([x, z])
        };
        // Darker cedar stands break up the broadleaf canopy above the
        // left-bank track and mark the saddle above the first fields.
        let cedars = |[x, z]: [f32; 2]| {
            [
                (149., 29., 25., 43., 0.34),
                (212., -39., 36., 18., -0.87),
                (-117., 95., 23., 48., -0.54),
                (171., 166., 43., 52., -0.22),
            ]
            .into_iter()
            .any(|(a, b, w, d, s)| {
                ((x - a + (z - b) * s) / w).hypot((z - b) / d)
                    < 1. + 0.11 * (x * 0.25 + z * 0.16).sin()
            })
        };
        scene
            .plants
            .retain(|p| p.id <= 310 || (!open(p.xz) && !cedars(p.xz)));
        // The stream is deliberately inside the open corridor. Add the
        // bank trees after clearing it and before spacing the wild stands.
        stream::canopy(scene, stock);
        ForestLayer {
            seed: 1939,
            bounds: [[-149., -68.], [274., 230.]],
            spacing: 4.22,
            clearance: 2.89,
        }
        .scatter(scene, surface, stock, |p| {
            if !cedars(p.xz) || open(p.xz) || p.surface.slope_rad > 1.15 {
                return None;
            }
            Some((2, 1.04 + 0.34 * p.variation(1) + 0.10 * p.patch(45, 16.)))
        })?;
        ForestLayer {
            seed: 5580,
            bounds: [[-508., -358.], [461., 634.]],
            spacing: 11.02,
            clearance: 6.5,
        }
        .scatter(scene, surface, stock, |p| {
            let [x, z] = p.xz;
            if self.inner(p.xz)
                || cedars(p.xz)
                || p.surface.slope_rad > 1.19
                || open(p.xz)
                || ((x + 38.) / 590.).hypot((z - 144.) / 584.) > 1.
            {
                return None;
            }
            let ravine = p.patch(450, 68.) + 0.32 * p.patch(426, 21.) - p.moisture() * 0.48;
            let (species, size) = if ravine < -0.84 {
                (2, 1.32)
            } else if p.patch(473, 64.) < 0. {
                (0, 2.14)
            } else {
                (1, 2.45)
            };
            Some((
                species,
                size * (0.83 + p.variation(12) * 0.33 + 0.13 * p.patch(78, 30.)),
            ))
        })?;
        ForestLayer {
            seed: 8494,
            bounds: [[-236., -120.], [284., 349.]],
            spacing: 6.5,
            clearance: 3.76,
        }
        .scatter(scene, surface, stock, |p| {
            let [x, z] = p.xz;
            if open(p.xz)
                || cedars(p.xz)
                || p.surface.slope_rad > 0.83
                || (self.inner(p.xz) && (z < 40. || x < 0.))
                || ((x + 1.) / 253.).hypot((z - 176.) / 205.) > 1.
            {
                return None;
            }
            let species = if p.patch(450, 68.) + p.patch(96, 18.) * 0.3 < -0.17 {
                2
            } else if p.variation(11) > 0.65 {
                0
            } else {
                1
            };
            Some((species, 0.72 + p.variation(8) * 0.55))
        })?;
        // Lines of scrub along the wet bank, the field boundaries and the
        // edge of the woods, with intermittent stands above the farm lane.
        ForestLayer {
            seed: 3600,
            bounds: [[-201., -125.], [232., 347.]],
            spacing: 4.67,
            clearance: 2.18,
        }
        .scatter(scene, surface, stock, |p| {
            let [x, z] = p.xz;
            if stream.touches(p.xz)
                || roads.iter().any(|r| r.touches(p.xz))
                || FARMS
                    .iter()
                    .any(|&[a, b, _, _]| (x - a).hypot(z - b) < 10.5)
                || (z.abs() < 9. && (39. ..91.).contains(&x))
            {
                return None;
            }
            let margin = (x + 90. + (z - 225.) * 0.42).abs();
            if z > 113.
                && (38. ..70.).contains(&margin)
                && p.patch(744, 18.) > 0.05
                && p.variation(6) < 0.52
            {
                return Some((
                    if p.variation(3) < 0.55 { 3 } else { 0 },
                    0.48 + p.variation(9) * 0.51,
                ));
            }
            if ((z > 77. && z < 190. && x > -39. && x < 43.)
                || summer_bank.touches(p.xz)
                || (z < -28. && x > 95.))
                && p.variation(4) < 0.55 + p.patch(655, 21.) * 0.65
            {
                if z < -40. && p.variation(9) < 0.09 {
                    return Some((0, 0.54 + p.variation(1) * 0.47));
                }
                return Some((3, 0.58 + p.variation(6) * 1.54));
            }
            None
        })?;
        // Low azaleas in breaks between outcrops. Keep the gully floors
        // and the foot-worn strip clear, including inside the hairpins.
        let banks: Vec<_> = self
            .forks
            .iter()
            .cloned()
            .map(|mut f| {
                f.radius = 7.5;
                f
            })
            .collect();
        ForestLayer {
            seed: 8694,
            bounds: [[102., -254.], [365., -6.]],
            spacing: 2.98,
            clearance: 1.93,
        }
        .scatter(scene, surface, stock, |p| {
            let [x, z] = p.xz;
            if p.surface.slope_rad > 0.91
                || roads.iter().any(|r| r.touches(p.xz))
                || stream.touches(p.xz)
                || p.patch(802, 9.) + 0.52 * p.variation(1) < 0.18
            {
                return None;
            }
            let flank = climb::exposed([x, z]) || ((x - 158.) / 38.).hypot((z + 10.) / 12.) < 1.;
            let bank = banks.iter().any(|f| f.touches(p.xz));
            (flank || bank).then(|| (3, 0.48 + 0.8 * p.variation(3)))
        })?;
        slips::regrow(scene, surface, stock, &roads)?;
        Self::coppice(scene, stock);
        Ok(())
    }

    // A maintained opening through the lower branches, including the
    // outside of hairpins and the turn on the saddle. Leave the pines,
    // high cedar crowns and the distant canopy in place. On the cut stems
    // a second storey of azaleas now takes the light.
    fn coppice(scene: &mut TerrainLayout, stock: &[Stock<'_>]) {
        let trail = &scene.tracks["saddle"];
        let road = &scene.tracks["forest"];
        let shrub = &stock[3];
        let id = shrub.variants[0];
        scene
            .woodland
            .insert(id.to_owned(), shrub.material.to_owned());
        let crowns = [&stock[0], &stock[1]].map(|s| {
            let design = sashiko_vegetation_cook::tree::woodland::Design::preset(s.material)
                .expect("broadleaf stock");
            (s.material, 0.5 * design.crown_m)
        });
        for tree in &mut scene.plants {
            let [x, z] = tree.xz;
            if !(88.0..=360.).contains(&x) || !(-260.0..=19.).contains(&z) {
                continue;
            }
            let distance = trail
                .distance_squared(tree.xz)
                .min(road.distance_squared(tree.xz))
                .sqrt();
            let lookout = (x - climb::LOOKOUT[0]).hypot(z - climb::LOOKOUT[1]) < 7.5;
            // Low branches extend further from a konara than from an
            // arakashi of the same scale. Include the shoulder and the
            // sideways sweep on a bend in the clear width.
            let species = scene.woodland.get(&tree.asset).map(String::as_str);
            let radius = crowns
                .iter()
                .find(|(name, _)| Some(*name) == species)
                .map(|(_, r)| *r);
            let reach = 2.58 + 0.78 * radius.unwrap_or(3.3) * tree.scale.min(1.3);
            if distance < reach || lookout {
                if radius.is_some() {
                    tree.asset = id.to_owned();
                    tree.trunk = shrub.trunk;
                    tree.scale = 0.33 + 0.51 * tree.scale.min(1.);
                }
                if tree.trunk == 0. {
                    let cap = if lookout {
                        0.43
                    } else {
                        (0.34 + 0.24 * (distance - 2.)).clamp(0.29, 1.21)
                    };
                    tree.scale = tree.scale.min(cap);
                }
            }
        }
    }

    // Fit the canopy to its neighbours first. The natural edge form
    // hangs low over the cut. Only the maintained strip needs the
    // narrower self-pruned crown, with the same stem and orientation.
    pub(in super::super) fn prune_cedars(
        scene: &mut TerrainLayout,
        first: usize,
        family: &CrownSet<'_>,
        counts: &mut [usize; 3],
    ) {
        let trail = &scene.tracks["saddle"];
        let road = &scene.tracks["forest"];
        let stock = family.stock;
        for tree in &mut scene.plants[first..] {
            let Some(form) = stock.variants[..2].iter().position(|&v| v == tree.asset) else {
                continue;
            };
            let reach = 2.58 + 0.39 * family.spread_m * tree.scale.min(1.3);
            if trail
                .distance_squared(tree.xz)
                .min(road.distance_squared(tree.xz))
                < reach * reach
            {
                tree.asset = stock.variants[2].to_owned();
                scene
                    .woodland
                    .entry(tree.asset.clone())
                    .or_insert_with(|| stock.material.to_owned());
                counts[form] -= 1;
                counts[2] += 1;
            }
        }
    }
}
