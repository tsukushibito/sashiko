mod stand;
use crate::{
    Result, export,
    raster::Panel,
    texture::{self, Image, grass::Maps},
};
use sashiko_vegetation_cook::{Vec3, grass::*};
pub use stand::profile;
use std::{fs, path::Path, sync::Arc};

#[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
pub struct Projections {
    pub footprint: Vec<[u8; 4]>,
    pub maps: Maps,
    pub coverage: [f32; 3],
    pub white: [f32; 3],
}
#[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
pub struct Levels {
    #[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
    pub design: GrassDesign,
    pub layers: [Arc<lod::Level>; 6],
    pub projected: Arc<Projections>,
}
pub struct Reference {
    #[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
    pub levels: Option<Arc<Levels>>,
    #[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
    pub verge: Option<Arc<Levels>>,
    pub design: GrassDesign,
    pub mesh: Arc<GrassReference>,
    #[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
    pub skeleton: Arc<GrassSkeleton>,
    pub maps: Arc<Maps>,
}
#[derive(Default)]
pub struct Cache {
    source: Option<Image>,
    levels: Option<Arc<Levels>>,
    verge: Option<Arc<Levels>>,
    sites: Option<(GrassDesign, Vec<Site>)>,
    geo: Option<(GrassDesign, Arc<GrassSkeleton>, Arc<GrassReference>)>,
    maps: Option<([[f32; 5]; 2], Arc<Maps>)>,
}
impl Cache {
    #[cfg(all(test, windows, feature = "desktop"))]
    pub(crate) fn fixture(d: &GrassDesign) -> Self {
        let img = || Image::build(4, |_, _| [255; 4]);
        let maps = Maps {
            color: img(),
            detail: img(),
            orm: img(),
        };
        Self {
            maps: Some((Self::material_key(d), Arc::new(maps))),
            ..Default::default()
        }
    }
    fn material_key(d: &GrassDesign) -> [[f32; 5]; 2] {
        d.plants
            .each_ref()
            .map(|p| [p.pigment, p.veins, p.transmission, p.roughness, p.injury])
    }

    fn geometry_key(d: &GrassDesign) -> GrassDesign {
        let mut geometry = d.clone();
        geometry.lod = Default::default();
        geometry.response = GrassResponse::presets();
        for p in &mut geometry.plants {
            p.pigment = 1.;
            p.veins = 0.;
            p.transmission = 0.;
            p.roughness = 0.5;
        }
        geometry
    }

    pub fn build(
        &mut self,
        d: &GrassDesign,
        root: &Path,
        cancel: impl Fn() -> bool,
    ) -> Result<Reference> {
        d.validate()?;
        let mut geometry = Self::geometry_key(d);
        let key = Self::material_key(d);
        geometry.lod = self
            .geo
            .as_ref()
            .map(|(old, ..)| old.lod)
            .unwrap_or_default();
        let changed = self.geo.as_ref().is_none_or(|(old, ..)| old != &geometry);
        if changed {
            if self
                .sites
                .as_ref()
                .is_none_or(|(a, _)| a.stand != d.stand || a.seed != d.seed || a.plot != d.plot)
            {
                self.sites = Some((d.clone(), distribute(d)));
            }
            let skeleton = grow_sites(d, &self.sites.as_ref().unwrap().1, &cancel)?;
            let mesh = tessellate_with(&skeleton, d.lod[0], &cancel)?;
            geometry.lod[0] = d.lod[0].geometry();
            self.geo = Some((geometry, Arc::new(skeleton), Arc::new(mesh)));
        }
        if self.maps.as_ref().is_none_or(|(old, _)| old != &key) {
            if self.source.is_none() {
                use sha2::{Digest, Sha256};
                if format!(
                    "{:x}",
                    Sha256::digest(fs::read(root.join("grass_fibre.png"))?)
                ) != FIBRE
                {
                    return Err("incorrect grass source".into());
                }
                self.source = Some(Image::source(root, "grass_fibre.png", false)?);
            }
            self.maps = Some((
                key,
                Arc::new(Maps::bake(d, self.source.as_ref().unwrap(), &cancel)?),
            ));
        }
        let (old, skeleton, mesh) = self.geo.as_mut().unwrap();
        if !changed && old.lod[0] != d.lod[0].geometry() {
            *mesh = Arc::new(tessellate_with(skeleton, d.lod[0], &cancel)?);
        }
        old.lod[0] = d.lod[0].geometry();
        let mut verge = None;
        let levels = if d.single().is_none() {
            let mut config = d.clone();
            config.response = GrassResponse::presets();
            config.lod = config.lod.map(lod::Settings::geometry);
            if self.levels.as_ref().is_none_or(|old| old.design != config) {
                let levels = Levels::cook(
                    &config,
                    skeleton,
                    &self.maps.as_ref().unwrap().1,
                    self.levels.as_ref(),
                    &cancel,
                )?;
                self.levels = Some(Arc::new(levels));
            }
            if config.stand.track > 0. && config.stand.pressure > 0. {
                // Keep a single continuous path. Cover the remaining test field
                // with the same population grown without trampling.
                config.stand.track = 0.;
                if self.verge.as_ref().is_none_or(|old| old.design != config) {
                    let sites = distribute(&config);
                    let plain = grow_sites(&config, &sites, &cancel)?;
                    self.verge = Some(Arc::new(Levels::cook(
                        &config,
                        &plain,
                        &self.maps.as_ref().unwrap().1,
                        self.verge.as_ref(),
                        cancel,
                    )?));
                }
                verge = self.verge.clone();
            } else {
                self.verge = None;
            }
            self.levels.clone()
        } else {
            None
        };
        Ok(Reference {
            levels,
            verge,
            design: d.clone(),
            skeleton: skeleton.clone(),
            mesh: mesh.clone(),
            maps: self.maps.as_ref().unwrap().1.clone(),
        })
    }
}
impl Reference {
    pub fn export(&self, folder: &Path) -> Result<()> {
        fs::create_dir_all(folder)?;
        let names = ["grass.png", "normal.png", "orm.png"];
        self.maps.color.save_png(&folder.join(names[0]))?;
        self.maps
            .detail
            .leaf_normal()
            .save_png(&folder.join(names[1]))?;
        self.maps.orm.save_png(&folder.join(names[2]))?;
        let mut material = export::foliage(self.design.name(), 0);
        material["pbrMetallicRoughness"]["roughnessFactor"] = 1.into();
        let parts = self
            .mesh
            .sections
            .iter()
            .map(|s| &s.mesh)
            .collect::<Vec<_>>();
        export::write_level(
            folder,
            "reference",
            &parts,
            &names,
            &serde_json::Value::Array(vec![material; parts.len()]),
        )?;
        fs::write(
            folder.join("preset.json"),
            serde_json::to_vec_pretty(&self.design)?,
        )?;
        Ok(())
    }
    pub fn compare(&self, out: &Path) -> Result<()> {
        const SIDE: usize = 640;
        let mut pixels = vec![[227, 231, 221, 255]; 2 * SIDE * SIDE];
        for (i, elevation) in [0.18f32, 1.18].into_iter().enumerate() {
            let mut frame = Panel {
                pixels: &mut pixels,
                depth: vec![f32::NEG_INFINITY; SIDE * SIDE],
                offset: i * SIDE,
                width: SIDE * 2,
                side: SIDE,
                shaded: true,
            };
            let front = Vec3::new(0., elevation.sin(), elevation.cos());
            let up = front.cross(Vec3::X);
            let span = self.mesh.span.max(self.mesh.height).max(0.001);
            for s in &self.mesh.sections {
                for tri in s.mesh.indices.as_chunks::<3>().0 {
                    let v = tri.map(|j| s.mesh.vertices[j as usize]);
                    frame.draw(
                        v,
                        v.map(|v| {
                            let p =
                                (v.position - Vec3::Y * (self.mesh.height * 0.5)) * (510. / span);
                            Vec3::new(320. + p.x(), 320. - p.dot(up), p.dot(front))
                        }),
                        &self.maps.color,
                    );
                }
            }
        }
        texture::save_png(
            &out.join(format!("{}-{}.png", self.design.name(), self.design.seed)),
            SIDE * 2,
            SIDE,
            pixels.as_flattened(),
        )
    }
}

impl Levels {
    fn cook(
        d: &GrassDesign,
        g: &GrassSkeleton,
        maps: &Maps,
        previous: Option<&Arc<Self>>,
        cancel: impl Fn() -> bool,
    ) -> Result<Self> {
        let same =
            previous.filter(|prev| Cache::geometry_key(&prev.design) == Cache::geometry_key(d));
        let mut layers = Vec::with_capacity(6);
        // A common height keeps the projection coordinates stable across LOD edits.
        let height = g
            .axes
            .iter()
            .flat_map(|a| (0..=8).map(move |i| a.point(i as f32 * 0.125).y()))
            .fold(0.03, f32::max)
            * 1.025;
        for l in 0..6 {
            if cancel() {
                return Err("cancelled".into());
            }
            let level = if let Some(old) = same.filter(|p| p.design.lod[l] == d.lod[l]) {
                old.layers[l].clone()
            } else if l < 3 {
                Arc::new(lod::blades(d, g, l, &cancel)?)
            } else {
                Arc::new(lod::projection::frames(d, height, l)?)
            };
            layers.push(level);
        }
        let projected = if let Some(old) = same.filter(|p| {
            p.design.lod[3..] == d.lod[3..]
                && Cache::material_key(&p.design) == Cache::material_key(d)
        }) {
            old.projected.clone()
        } else {
            let side = maps.color.side;
            let sample = |tile: usize, u: f32, v: f32| {
                let x = (((tile as f32 + u) * side as f32 / 16.) as usize).min(side - 1);
                let y = ((v * side as f32) as usize).min(side - 1);
                [&maps.color, &maps.detail, &maps.orm].map(|m| m.at(x, y))
            };
            let atlas = lod::projection::bake(d, g, height, sample, cancel)?;
            let [color, detail, orm] = atlas.maps.map(|pixels| Image {
                pixels,
                side: lod::projection::SIDE,
            });
            Arc::new(Projections {
                maps: Maps { color, detail, orm },
                footprint: atlas.footprint,
                coverage: atlas.coverage,
                white: atlas.white,
            })
        };
        Ok(Self {
            design: d.clone(),
            layers: layers.try_into().unwrap(),
            projected,
        })
    }
}
