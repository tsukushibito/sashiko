//! Biome authoring. Names and properties belong to the project. The catalog
//! has no built-in landscape, species or material vocabulary.
use super::{Grid, bounded, identifier};
use crate::invalid;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

mod blend;
pub(super) use blend::quantize;
mod environment;
mod scatter;
pub use environment::EnvironmentProvider;
mod source;
pub use source::{BiomeSource, CellEdits, InstanceEdit, MaterialPaint, Paint, parse_id};

/// A range is fully active between the limits. Outside them, fade to zero
/// over 'falloff' in the units of the field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub min: f32,
    pub max: f32,
    #[serde(default)]
    pub falloff: f32,
}

impl Condition {
    pub fn weight(&self, value: f32) -> f32 {
        let d = (self.min - value).max(value - self.max);
        if d <= 0.0 {
            return 1.0;
        }
        if d >= self.falloff {
            return 0.0;
        }
        let t = 1.0 - d / self.falloff;
        t * t * (3.0 - 2.0 * t)
    }
}

/// The offline project adapter supplies the base height and optional named
/// fields. Linear gradients and noise are data, in world metres.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EnvironmentField {
    pub base: f32,
    pub gradient: [f32; 2],
    pub per_height: f32,
    pub noise: f32,
    pub wavelength_m: f32,
    pub provider: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScatterRule {
    pub asset: String,
    pub scale: [f32; 2],
    pub spacing_m: f32,
    /// A fixed candidate rate keeps individual IDs independent of density.
    pub candidates_per_m2: f32,
    /// Continuous density modulation from patch noise in world metres.
    #[serde(default)]
    pub cluster_m: Option<f32>,
    #[serde(default)]
    pub ground_cover: bool,
    #[serde(default)]
    pub conditions: BTreeMap<String, Condition>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BiomeCatalog {
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paging: Option<super::SurfacePaging>,
    /// Material slots are shared with the project's terrain palette.
    pub materials: Vec<String>,
    pub fallback: String,
    #[serde(default)]
    pub fields: BTreeMap<String, EnvironmentField>,
    #[serde(default)]
    pub rules: BTreeMap<String, ScatterRule>,
}

/// A file per ID. Collection fields merge by name, including zero weights
/// which turn off a material or a rule inherited from the parent.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BiomeDefinition {
    pub parent: Option<String>,
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub priority: Option<i16>,
    pub blend_m: Option<f32>,
    pub conditions: BTreeMap<String, Condition>,
    pub surface: BTreeMap<String, f32>,
    /// Desired counts per square metre, keyed by rule ID.
    pub scatter: BTreeMap<String, f32>,
    pub properties: BTreeMap<String, serde_json::Value>,
}

impl BiomeDefinition {
    fn inherit(&mut self, child: &Self) {
        self.parent = None;
        self.name.clone_from(&child.name);
        self.color = child.color.or(self.color);
        self.priority = child.priority.or(self.priority);
        self.blend_m = child.blend_m.or(self.blend_m);
        self.conditions.extend(child.conditions.clone());
        self.surface.extend(child.surface.clone());
        self.scatter.extend(child.scatter.clone());
        self.properties.extend(child.properties.clone());
    }
}

use super::{MAX_BIOMES, MAX_FIELDS, MAX_MATERIALS};

fn unique_names<'a>(names: impl IntoIterator<Item = &'a String>) -> io::Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for name in names {
        if !identifier(name) || !seen.insert(name.to_ascii_lowercase()) {
            return Err(invalid(format!("invalid or duplicate ID: {name}")));
        }
    }
    Ok(())
}

fn valid_rule(r: &ScatterRule) -> bool {
    identifier(&r.asset)
        && r.scale[0] > 0.
        && r.scale[0] <= r.scale[1]
        && r.scale[1].is_finite()
        && (0.0..=1024.0).contains(&r.spacing_m)
        && r.candidates_per_m2 > 0.
        && r.candidates_per_m2 <= 256.
        && r.cluster_m
            .is_none_or(|size| size >= 0.01 && size.is_finite())
}

impl BiomeSource {
    /// Validate and resolve once per cook, in canonical ID order.
    pub fn resolve(&self) -> io::Result<BTreeMap<String, BiomeDefinition>> {
        let c = &self.catalog;
        if self.definitions.len() > MAX_BIOMES
            || !self.definitions.contains_key(&c.fallback)
            || !(1..=MAX_MATERIALS).contains(&c.materials.len())
            || c.fields.len() + 2 > MAX_FIELDS
            || c.rules.len() > 256
        {
            return Err(invalid("invalid catalog limits or missing fallback biome"));
        }
        unique_names(self.definitions.keys())?;
        if self
            .definitions
            .keys()
            .any(|k| k.eq_ignore_ascii_case("catalog"))
        {
            return Err(invalid("reserved biome ID: catalog"));
        }
        unique_names(c.materials.iter())?;
        unique_names(c.rules.keys())?;
        unique_names(c.fields.keys())?;
        for (id, f) in &c.fields {
            if matches!(id.as_str(), "elevation" | "slope")
                || ![
                    f.base,
                    f.per_height,
                    f.noise,
                    f.wavelength_m,
                    f.gradient[0],
                    f.gradient[1],
                ]
                .iter()
                .all(|x| x.is_finite())
                || (f.noise != 0. && f.wavelength_m < 0.01)
                || f.provider.as_ref().is_some_and(|s| !identifier(s))
            {
                return Err(invalid(format!("invalid field {id}")));
            }
        }
        let conditions = |m: &BTreeMap<String, Condition>| {
            m.iter().all(|(k, r)| {
                (matches!(k.as_str(), "elevation" | "slope") || c.fields.contains_key(k))
                    && r.min.is_finite()
                    && r.max.is_finite()
                    && r.min <= r.max
                    && r.falloff.is_finite()
                    && r.falloff >= 0.
            })
        };
        for (id, rule) in &c.rules {
            if !valid_rule(rule) || !conditions(&rule.conditions) {
                return Err(invalid(format!("invalid scatter rule {id}")));
            }
        }
        let mut result = BTreeMap::new();
        for key in self.definitions.keys() {
            let mut path = Vec::new();
            let mut current = Some(key);
            while let Some(id) = current {
                let def = self
                    .definitions
                    .get(id)
                    .ok_or_else(|| invalid(format!("unknown parent {id} of {key}")))?;
                if path.len() == self.definitions.len() {
                    return Err(invalid(format!("inheritance cycle at {key}")));
                }
                path.push(def);
                current = def.parent.as_ref();
            }
            let mut def = BiomeDefinition::default();
            for child in path.into_iter().rev() {
                def.inherit(child);
            }
            let sum: f32 = def.surface.values().sum();
            if def.name.trim().is_empty()
                || def.color.is_none()
                || !conditions(&def.conditions)
                || !(0.0..=1024.).contains(&def.blend_m.unwrap_or_default())
                || !sum.is_finite()
                || sum <= 0.
                || def
                    .surface
                    .iter()
                    .any(|(id, v)| !c.materials.contains(id) || *v < 0.)
                || def.scatter.iter().any(|(id, v)| {
                    c.rules
                        .get(id)
                        .is_none_or(|r| !(0.0..=r.candidates_per_m2).contains(v))
                })
                || !super::habitat::valid_properties(&def.properties)
            {
                return Err(invalid(format!(
                    "invalid biome {key}: check name, color, conditions, materials, scatter and properties"
                )));
            }
            result.insert(key.clone(), def);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{Limits, WorldSource};
    use serde_json::json;

    fn example() -> (Grid, BiomeSource) {
        let grid = Grid {
            world: "moon".into(),
            base: 1,
            origin: [-4, -4],
            dimensions: [2, 2],
            region_m: 4,
            step_m: 2,
        };
        let catalog = serde_json::from_value(
            json!({"seed":7,"materials":["dust","ore"],"fallback":"plain",
            "fields":{"flux":{}}}),
        )
        .unwrap();
        let definitions=serde_json::from_value(json!({
            "plain":{"name":"平原","color":[20,20,20],"surface":{"dust":1},"properties":{"gravity":2}},
            "vein":{"parent":"plain","name":"鉱脈","surface":{"dust":0,"ore":1},
                "conditions":{"flux":{"min":1,"max":2}},"blend_m":4}
        })).unwrap();
        (
            grid,
            BiomeSource {
                catalog,
                definitions,
                edits: CellEdits::default(),
            },
        )
    }

    #[test]
    fn another_game_can_inherit_blend_and_override_a_seam() -> io::Result<()> {
        let (grid, mut src) = example();
        let resolved = src.resolve()?;
        assert_eq!(resolved["vein"].properties["gravity"], 2);
        struct Flux;
        impl EnvironmentProvider for Flux {
            fn elevation(&self, _: [f32; 2]) -> f32 {
                0.
            }
            fn field(&self, _: &str, [x, _]: [f32; 2]) -> io::Result<f32> {
                Ok(if x >= 0. { 1. } else { 0. })
            }
        }
        src.catalog.fields.get_mut("flux").unwrap().provider = Some("flux".into());
        let original = src.bake(&grid, &Flux)?;
        let weights = original.biome_weights();
        assert_eq!(&weights[..10], &[255, 0, 170, 85, 85, 170, 0, 255, 0, 255]);
        src.edits.biomes.insert(
            [0, 0],
            Paint {
                biome: "plain".into(),
                strength: 1.,
            },
        );
        src.edits
            .environment
            .insert([2, 2], BTreeMap::from([("flux".into(), 1.)]));
        let changed = src.bake(&grid, &Flux)?;
        let edited = changed.biome_weights();
        assert_eq!(&edited[24..26], &[255, 0]);
        assert_eq!(&weights[..24], &edited[..24]);
        assert_eq!(&weights[26..], &edited[26..]);
        let path = std::env::temp_dir().join(format!(
            "sashiko-catalog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let doc = WorldSource {
            biomes: Some(src),
            ..Default::default()
        };
        let limits = Limits {
            placements: 0,
            samples: 0,
        };
        doc.write(&path, &grid, limits)?;
        assert_eq!(WorldSource::read(&path, &grid, limits)?, doc);
        std::fs::rename(path.join("1-1"), path.join("0-1"))?;
        assert!(WorldSource::read(&path, &grid, limits).is_err());
        std::fs::remove_dir_all(path)
    }

    #[test]
    fn scatter_is_partition_independent_and_respects_clearances() -> io::Result<()> {
        struct Moon;
        impl EnvironmentProvider for Moon {
            fn elevation(&self, _: [f32; 2]) -> f32 {
                0.
            }
            fn allows(&self, _: &ScatterRule, xz: [f32; 2], _: f32) -> bool {
                xz[1] > -3.
            }
        }
        let (mut grid, mut source) = example();
        source.catalog.rules.insert(
            "ore".into(),
            serde_json::from_value(json!({
                "asset":"quartz","scale":[1,2],"candidates_per_m2":2,"spacing_m":0.9
            }))?,
        );
        source
            .definitions
            .get_mut("plain")
            .unwrap()
            .scatter
            .insert("ore".into(), 2.);
        let original = source.bake(&grid, &Moon)?;
        let list = |map: &super::super::BiomeMap| {
            map.instances()
                .map(|g| (g.id, *g))
                .collect::<BTreeMap<_, _>>()
        };
        let first = list(&original);
        assert!(first.len() > 12);
        for p in first.values() {
            assert!(p.xz[1] > -3.);
            for q in first.values().filter(|q| q.id != p.id) {
                assert!((p.xz[0] - q.xz[0]).hypot(p.xz[1] - q.xz[1]) >= 0.9);
            }
        }
        grid.region_m = 8;
        grid.dimensions = [1, 1];
        assert_eq!(first, list(&source.bake(&grid, &Moon)?));
        // Decreasing a zero-clearance rate strictly subsamples the same addresses.
        source.catalog.rules.get_mut("ore").unwrap().spacing_m = 0.;
        let all = list(&source.bake(&grid, &Moon)?);
        source
            .definitions
            .get_mut("plain")
            .unwrap()
            .scatter
            .insert("ore".into(), 0.5);
        let thin = list(&source.bake(&grid, &Moon)?);
        assert!(thin.len() < all.len() && !thin.is_empty());
        assert!(thin.values().all(|g| all.get(&g.id) == Some(g)));
        let (a, b) = (thin.values().next().unwrap(), thin.values().last().unwrap());
        let pin = |xz| InstanceEdit::Pin {
            rule: "ore".into(),
            xz,
            yaw: a.yaw,
            scale: a.scale,
        };
        source.edits.instances.insert(a.id, pin(a.xz));
        source.edits.instances.insert(
            b.id,
            InstanceEdit::Exclude {
                rule: "ore".into(),
                xz: b.xz,
            },
        );
        let changed = list(&source.bake(&grid, &Moon)?);
        assert!(changed[&a.id].pinned);
        assert!(!changed.contains_key(&b.id));
        assert_eq!(changed.len() + 1, thin.len());
        source
            .definitions
            .get_mut("plain")
            .unwrap()
            .scatter
            .insert("ore".into(), 0.);
        let pinned = list(&source.bake(&grid, &Moon)?);
        assert_eq!(pinned.len(), 1);
        assert_eq!(pinned[&a.id], changed[&a.id]);
        source.catalog.rules.get_mut("ore").unwrap().spacing_m = 1.;
        source.edits.instances.insert(b.id, pin(a.xz));
        assert!(source.bake(&grid, &Moon).is_err());
        source.edits.instances.insert(b.id, pin([1., -3.5]));
        assert!(source.bake(&grid, &Moon).is_err());
        source.catalog.rules.get_mut("ore").unwrap().ground_cover = true;
        assert!(source.validate(&grid).is_err());
        Ok(())
    }

    #[test]
    fn environment_and_blends_survive_binary_round_trip() -> io::Result<()> {
        struct Moon;
        impl EnvironmentProvider for Moon {
            fn elevation(&self, [x, _]: [f32; 2]) -> f32 {
                x
            }
            fn field(&self, id: &str, _: [f32; 2]) -> io::Result<f32> {
                assert_eq!(id, "moon_flux");
                Ok(1.)
            }
        }
        let (grid, mut source) = example();
        source.catalog.paging = Some(crate::world::SurfacePaging { side: 8, gutter: 1 });
        source.catalog.rules.insert(
            "ore".into(),
            serde_json::from_value(json!({
                "asset":"quartz","scale":[1,2],"candidates_per_m2":1,"spacing_m":0
            }))?,
        );
        source
            .definitions
            .get_mut("plain")
            .unwrap()
            .scatter
            .insert("ore".into(), 1.);
        let flux = source.catalog.fields.get_mut("flux").unwrap();
        flux.provider = Some("moon_flux".into());
        flux.per_height = 0.125;
        source
            .edits
            .environment
            .insert([0, 0], BTreeMap::from([("flux".into(), 2.)]));
        let map = source.bake(&grid, &Moon)?;
        assert_eq!(map.instances().count(), 64);
        assert!(map.sample([-4.01, 0.]).is_none());
        let corner = map.sample([4., 4.]).unwrap();
        assert_eq!(corner.environment("slope"), Some(45.));
        assert_eq!(corner.environment("flux"), Some(1.5));
        assert_eq!(map.sample([0., 0.]).unwrap().overrides(), 1);
        assert_eq!(
            map.sample([1., 0.]).unwrap().environment("flux"),
            Some(1.625)
        );
        assert_eq!(corner.dominant().id, "vein");
        assert_eq!(corner.property("gravity"), 2.);
        let layers = super::super::Layers {
            biomes: Some(map.into()),
            ..Default::default()
        };
        let path = std::env::temp_dir().join(format!(
            "sashiko-field-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let limits = Limits {
            placements: 0,
            samples: 0,
        };
        let rev = layers.clone().cook(&grid, limits, &path)?;
        let opened = super::super::Layers::open(&path, &grid, limits)?;
        assert_eq!(opened.revision, rev);
        assert_eq!(opened.layers, layers);
        opened.verify_pages()?;
        let dir = path.join(rev.to_string()).join("surface");
        std::fs::write(dir.join("0-1-0.page"), [0])?;
        let lazy = super::super::Layers::open(&path, &grid, limits)?;
        assert!(lazy.verify_pages().is_err());
        std::fs::write(path.join(rev.to_string()).join("1-0-biomes.bin"), [0])?;
        assert!(super::super::Layers::open(&path, &grid, limits).is_err());
        std::fs::remove_dir_all(path)
    }

    #[test]
    fn rejects_cycles_missing_fields_and_foreign_materials() {
        let (_, base) = example();
        for parent in ["missing", "vein"] {
            let mut src = base.clone();
            src.definitions.get_mut("plain").unwrap().parent = Some(parent.into());
            assert!(src.resolve().is_err());
        }
        let mut src = base.clone();
        src.catalog.fields.clear();
        assert!(src.resolve().is_err());
        let mut src = base.clone();
        src.definitions
            .get_mut("vein")
            .unwrap()
            .properties
            .insert("gravity".into(), json!(1.0e100));
        assert!(src.resolve().is_err());
        let mut src = base;
        src.catalog.materials.pop();
        assert!(src.resolve().is_err());
    }
}
