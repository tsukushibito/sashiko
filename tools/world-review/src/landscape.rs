//! Shared diagnostics for the runtime page producer, the review map and
//! Codex instructions. A color grid is prepared once per version/layer.
use crate::{Digest, Image, Metadata, Result, ReviewLayer, Subject, Target, Viewpoint, invalid};
use sashiko::asset::world::{BiomeMap, Generated, Grid, Layers, RuleInfo};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub rule: String,
    pub asset: String,
    pub xz: [f32; 2],
    pub yaw: f32,
    pub scale: f32,
    pub pinned: bool,
}

impl Instance {
    pub fn new(g: &Generated, r: &RuleInfo) -> Self {
        Self {
            id: format!("{:016x}", g.id),
            rule: r.id.clone(),
            asset: r.asset.clone(),
            xz: g.xz,
            yaw: g.yaw,
            scale: g.scale,
            pinned: g.pinned,
        }
    }
    pub(crate) fn valid(&self, grid: &Grid) -> bool {
        self.id.len() == 16
            && self
                .id
                .bytes()
                .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
            && !self.rule.is_empty()
            && !self.asset.is_empty()
            && grid.region(self.xz).is_some()
            && self.yaw.is_finite()
            && self.scale.is_finite()
            && self.scale > 0.
    }
}

/// Numeric inputs and weights, independent of the current visualization.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Location {
    pub xz: [f32; 2],
    pub biome: String,
    pub weights: BTreeMap<String, f32>,
    pub surface: BTreeMap<String, f32>,
    pub environment: BTreeMap<String, f32>,
    pub overrides: u8,
}
impl Location {
    pub fn at(map: &BiomeMap, xz: [f32; 2]) -> Option<Self> {
        let sample = map.sample(xz)?;
        let positive = |v: &(_, f32)| v.1 > 0.;
        Some(Self {
            xz,
            biome: sample.dominant().id.clone(),
            weights: map
                .biomes()
                .iter()
                .enumerate()
                .map(|(i, v)| (v.id.clone(), sample.weight(i).unwrap()))
                .filter(positive)
                .collect(),
            surface: map
                .materials()
                .iter()
                .enumerate()
                .map(|(i, v)| (v.clone(), sample.material(i).unwrap()))
                .filter(positive)
                .collect(),
            environment: map
                .fields()
                .iter()
                .map(|v| (v.clone(), sample.environment(v).unwrap()))
                .collect(),
            overrides: sample.overrides(),
        })
    }
}
impl Target {
    pub fn focus(&self) -> Option<[f32; 2]> {
        match &self.subject {
            Subject::Generated { instance } => Some(instance.xz),
            Subject::Terrain { center, .. } => Some([center[0] as f32, center[2] as f32]),
            Subject::Manual { placement } => Some([placement.x.into(), placement.z.into()]),
            Subject::Image { .. } => None,
        }
    }
    pub(crate) fn describe(
        &mut self,
        map: &BiomeMap,
        routes: Option<&sashiko::asset::world::route::Routes>,
    ) {
        self.route = self
            .focus()
            .and_then(|p| routes?.at(p))
            .map(|(r, _)| r.id().to_owned());
        self.landscape = self.focus().and_then(|xz| Location::at(map, xz));
    }
}

const PALETTE: [[u8; 3]; 8] = [
    [235, 178, 93],
    [159, 139, 155],
    [44, 139, 109],
    [163, 201, 85],
    [208, 231, 255],
    [240, 106, 97],
    [78, 142, 247],
    [189, 112, 217],
];
fn ramp(t: f32) -> [u8; 3] {
    let gradient = [
        [28, 43, 82],
        [48, 117, 173],
        [60, 186, 166],
        [238, 218, 106],
        [242, 100, 73],
    ];
    let x = t.clamp(0., 1.) * 4.;
    let i = (x as usize).min(3);
    std::array::from_fn(|k| {
        let a = gradient[i][k] as f32;
        (a + (gradient[i + 1][k] as f32 - a) * (x - i as f32)).round() as u8
    })
}

pub fn layers(map: &BiomeMap) -> Vec<(ReviewLayer, String)> {
    use ReviewLayer::*;
    let mut items = vec![
        (Surface, "通常の地表".into()),
        (Biomes, "バイオーム".into()),
        (Blend, "境界の混合度".into()),
        (Materials, "地表材質".into()),
        (Density, "生成密度".into()),
        (Overrides, "上書き".into()),
        (Protected, "保護区域".into()),
        (Routes, "道と川".into()),
        (WaterDepth, "水深 (m)".into()),
    ];
    for (i, name) in map.fields().iter().enumerate() {
        let label = match name.as_str() {
            "elevation" => "標高 (m)",
            "slope" => "傾斜 (°)",
            "temperature" => "気温",
            "moisture" => "湿度",
            _ => name,
        };
        items.push((Environment(i as u8), label.to_string()));
    }
    items
}

#[derive(Debug)]
pub struct Colors {
    size: [usize; 2],
    origin: [f32; 2],
    step: f32,
    pixels: Vec<[u8; 3]>,
}

fn density(map: &BiomeMap) -> Vec<f32> {
    let [width, height] = map.size();
    let grid = map.grid();
    let mut bins = vec![0.; width * height];
    for g in map.instances() {
        let [x, y] = std::array::from_fn(|i| {
            ((g.xz[i] - grid.origin[i] as f32) / f32::from(grid.step_m)).round() as usize
        });
        // Fixed local kernel. Adding a plant never changes the scale elsewhere.
        for j in y.saturating_sub(3)..(y + 4).min(height) {
            for i in x.saturating_sub(3)..(x + 4).min(width) {
                let d = i.abs_diff(x).pow(2) + j.abs_diff(y).pow(2);
                bins[j * width + i] += (1. - d as f32 / 12.).max(0.);
            }
        }
    }
    bins
}

impl Colors {
    pub fn new(
        map: &BiomeMap,
        reference: &BiomeMap,
        layer: ReviewLayer,
        rules: sashiko::authoring::world::TerrainRules,
        routes: Option<&sashiko::asset::world::route::Routes>,
    ) -> Result<Self> {
        use ReviewLayer::*;
        let grid = map.grid();
        let [width, height] = map.size();
        let origin = grid.origin.map(|i| i as f32);
        let step = f32::from(grid.step_m);
        let point = |i: usize| {
            [
                origin[0] + (i % width) as f32 * step,
                origin[1] + (i / width) as f32 * step,
            ]
        };
        if map.grid() != reference.grid() || map.fields() != reference.fields() {
            return Err(invalid(
                "review layers require the same coordinates and environment schema",
            ));
        }
        let range = if let Environment(i) = layer {
            let field = map
                .fields()
                .get(usize::from(i))
                .ok_or_else(|| invalid("unknown environment channel"))?;
            let [lo, hi] = reference.environment_range(field).unwrap();
            Some((field, lo, (hi - lo).max(1e-6)))
        } else {
            None
        };
        let counts = (layer == Density).then(|| density(map));
        let mut pixels = Vec::with_capacity(width * height);
        for i in 0..width * height {
            let s = map
                .sample(point(i))
                .ok_or_else(|| invalid("invalid map sample"))?;
            let rgb = match layer {
                Surface | Biomes => s.dominant().color,
                Protected => {
                    if (rules.editable)(point(i).map(|x| (x / step).round() as i16)) {
                        [70, 105, 97]
                    } else {
                        [231, 95, 74]
                    }
                }
                Routes => match routes.and_then(|r| r.at(point(i))) {
                    Some((_, hit)) if hit.weight < 1. => [124, 102, 89],
                    Some((line, _)) if line.section().is_river() => [70, 193, 230],
                    Some(_) => [246, 189, 83],
                    None => [46, 56, 71],
                },
                WaterDepth => routes
                    .and_then(|r| r.water(point(i), s.environment("elevation")?))
                    .map_or([46, 56, 71], |w| depth_color(w.depth)),
                Blend => ramp(
                    2. * (1.
                        - (0..map.biomes().len())
                            .map(|i| s.weight(i).unwrap())
                            .fold(0., f32::max)),
                ),
                Environment(_) => {
                    let (field, lo, width) = range.unwrap();
                    ramp((s.environment(field).unwrap() - lo) / width)
                }
                Materials => std::array::from_fn(|k| {
                    (0..map.materials().len())
                        .map(|i| f32::from(PALETTE[i][k]) * s.material(i).unwrap())
                        .sum::<f32>()
                        .round() as u8
                }),
                Density => ramp(counts.as_ref().unwrap()[i].ln_1p() / 3.6),
                Overrides => match s.overrides() {
                    0 => [46, 56, 71],
                    1 => [63, 190, 226],
                    2 => [246, 189, 83],
                    4 => [167, 114, 239],
                    8 => [115, 210, 150],
                    _ => [239, 106, 101],
                },
            };
            pixels.push(rgb);
        }
        Ok(Self {
            size: [width, height],
            origin,
            step,
            pixels,
        })
    }

    pub fn color(&self, xz: [f32; 2]) -> [u8; 3] {
        let [x, z] = std::array::from_fn(|i| {
            ((xz[i] - self.origin[i]) / self.step)
                .round()
                .clamp(0., (self.size[i] - 1) as f32) as usize
        });
        self.pixels[z * self.size[0] + x]
    }
}

fn depth_color(depth: f32) -> [u8; 3] {
    let t = (depth / 3.).clamp(0., 1.);
    [178. - 159. * t, 239. - 153. * t, 240. - 45. * t].map(|v| v.round() as u8)
}

pub fn legend(map: &BiomeMap, layer: ReviewLayer) -> Vec<([u8; 3], String)> {
    use ReviewLayer::*;
    match layer {
        Surface => vec![],
        Protected => vec![
            ([70, 105, 97], "編集可".into()),
            ([231, 95, 74], "保護".into()),
        ],
        Routes => vec![
            ([246, 189, 83], "道".into()),
            ([70, 193, 230], "川".into()),
            ([124, 102, 89], "周辺".into()),
        ],
        WaterDepth => vec![
            (depth_color(0.), "0 m".into()),
            (depth_color(1.5), "1.5 m".into()),
            (depth_color(3.), "3 m 以上".into()),
        ],
        Biomes => map
            .biomes()
            .iter()
            .map(|d| (d.color, d.name.clone()))
            .collect(),
        Materials => PALETTE
            .into_iter()
            .zip(map.materials().iter().cloned())
            .collect(),
        Overrides => vec![
            ([63, 190, 226], "環境".into()),
            ([246, 189, 83], "分布".into()),
            ([167, 114, 239], "密度".into()),
            ([115, 210, 150], "材質".into()),
            ([239, 106, 101], "複合".into()),
        ],
        _ => vec![
            (ramp(0.), "低".into()),
            (ramp(0.5), "中".into()),
            (ramp(1.), "高".into()),
        ],
    }
}

mod overview;
pub use overview::write_overview;

impl crate::Review {
    pub(crate) fn layers(&self, revision: Digest) -> Result<Layers> {
        let snapshot = Layers::open(
            &self.version(revision).join("world"),
            &self.project.grid,
            self.project.limits,
        )?;
        if snapshot.revision != revision {
            return Err(invalid("review generation changed"));
        }
        Ok(snapshot.layers)
    }
    /// Output numbering and metadata deliberately match the desktop host.
    pub fn overview(
        &self,
        pose: Viewpoint,
        backend: &str,
        scope: Option<crate::Scope>,
        output: &Path,
    ) -> Result<()> {
        let base = self.layers(self.data.base)?;
        let reference = base
            .biomes
            .as_deref()
            .ok_or_else(|| invalid("バイオームのない作品です"))?;
        fs::create_dir(output)?;
        write_overview(
            &output.join("0000"),
            &base,
            (reference, self.project.terrain),
            self.data.base,
            pose,
            backend,
            false,
        )?;
        if let Some(scope) = scope {
            let revision = self.chosen(scope)?.revision;
            write_overview(
                &output.join("0001"),
                &self.layers(revision)?,
                (reference, self.project.terrain),
                revision,
                pose,
                backend,
                true,
            )?;
        }
        Ok(())
    }
    pub fn compare_overview(&self, key: &str, scope: crate::Scope) -> Result<crate::Pair> {
        let frame = &self
            .data
            .frames
            .get(key)
            .ok_or_else(|| invalid("missing overview"))?;
        let stage = self.render_stage()?;
        let output = stage.path().join("shots");
        self.overview(frame.viewpoint, &frame.backend, Some(scope), &output)?;
        self.store_comparison(key, scope, &output, 0)
    }
}
