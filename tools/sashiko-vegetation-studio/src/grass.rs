use crate::{
    Result, export,
    raster::Panel,
    texture::{self, Image, grass::Maps},
};
use sashiko_vegetation_cook::{Vec3, grass::*};
use std::{fs, path::Path, sync::Arc};

pub struct Reference {
    pub design: GrassDesign,
    pub mesh: Arc<GrassReference>,
    #[cfg_attr(not(all(windows, feature = "desktop")), allow(dead_code))]
    pub skeleton: Arc<GrassSkeleton>,
    pub maps: Arc<Maps>,
}
#[derive(Default)]
pub struct Cache {
    source: Option<Image>,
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

    pub fn build(
        &mut self,
        d: &GrassDesign,
        root: &Path,
        cancel: impl Fn() -> bool,
    ) -> Result<Reference> {
        d.validate()?;
        let mut geometry = d.clone();
        let key = Self::material_key(d);
        for p in &mut geometry.plants {
            p.pigment = 1.;
            p.veins = 0.;
            p.transmission = 0.;
            p.roughness = 0.5;
        }
        if self.geo.as_ref().is_none_or(|(old, ..)| old != &geometry) {
            if self
                .sites
                .as_ref()
                .is_none_or(|(a, _)| a.stand != d.stand || a.seed != d.seed || a.plot != d.plot)
            {
                self.sites = Some((d.clone(), distribute(d)));
            }
            let skeleton = grow_sites(d, &self.sites.as_ref().unwrap().1, &cancel)?;
            let mesh = tessellate(&skeleton, &cancel)?;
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
                Arc::new(Maps::bake(d, self.source.as_ref().unwrap(), cancel)?),
            ));
        }
        let (_, skeleton, mesh) = self.geo.as_ref().unwrap();
        Ok(Reference {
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
