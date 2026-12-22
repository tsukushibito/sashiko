use super::*;
use std::collections::BTreeSet;

pub const TERRAIN_FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerrainSource {
    Generated {
        landform: Landform,
    },
    Uniform {
        sample: TerrainSample,
    },
    /// One immutable north-to-south, row-major input. No duplicate seam samples.
    Raster {
        samples: Arc<[TerrainSample]>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainRecipe {
    pub grid: TerrainGrid,
    pub seed: u64,
    pub source: TerrainSource,
    #[serde(default)]
    pub erosion: Erosion,
}

impl TerrainRecipe {
    pub fn validate(&self) -> io::Result<()> {
        self.erosion.validate(self.grid)?;
        match &self.source {
            TerrainSource::Generated { landform } => landform.validate(self.grid),
            TerrainSource::Uniform { sample } if sample.valid() => Ok(()),
            TerrainSource::Raster { samples }
                if samples.len() == self.grid.sample_count()
                    && samples.iter().all(TerrainSample::valid) =>
            {
                Ok(())
            }
            _ => Err(invalid("invalid terrain source")),
        }
    }
    pub fn generate(&self) -> io::Result<TerrainSnapshot> {
        self.generate_with_report().map(|pair| pair.0)
    }
    pub fn generate_with_report(&self) -> io::Result<(TerrainSnapshot, ErosionReport)> {
        self.generate_tracked(None).map(|(s, r, _)| (s, r))
    }
    pub(crate) fn generate_tracked(
        &self,
        strata: Option<&BedrockSettings>,
    ) -> io::Result<(TerrainSnapshot, ErosionReport, bedrock::History)> {
        self.validate()?;
        let w = self.grid.dimensions()[0];
        let mut history =
            strata.map(|_| vec![bedrock::Transport::default(); self.grid.sample_count()]);
        let mut data = match &self.source {
            TerrainSource::Uniform { sample } => vec![*sample; self.grid.sample_count()],
            TerrainSource::Raster { samples } => samples.to_vec(),
            TerrainSource::Generated { landform } => {
                landform.generate(self.grid, self.seed, history.as_deref_mut())
            }
        };
        if let Some(key) = strata.and_then(BedrockSettings::relief_key)
            && matches!(self.source, TerrainSource::Generated { .. })
            && let Some(sites) = history.as_deref_mut()
        {
            geology::exfoliate(self.grid, self.seed, &mut data, sites, key);
        }
        let report = self
            .erosion
            .run(self.grid, &mut data, history.as_deref_mut())?;
        if matches!(self.source, TerrainSource::Generated { .. }) {
            geology::classify(self.grid, &mut data);
        }
        let terrain =
            TerrainSnapshot::from_fn(self.grid, 0, |[x, z]| data[z * w + x]).map_err(invalid)?;
        Ok((terrain, report, history.map(Arc::from)))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainLayer {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub locked: bool,
    pub opacity: f32,
    pub mask: Option<BrushPath>,
    /// Strokes keep stable addresses within their layer, even when duplicated.
    pub strokes: Vec<TerrainStroke>,
}

impl TerrainLayer {
    pub fn new(id: u64, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            enabled: true,
            locked: false,
            opacity: 1.,
            mask: None,
            strokes: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainDocument {
    /// Enable derived strata for this source. Existing projects keep their original bed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bedrock: Option<BedrockSettings>,
    #[serde(default, skip_serializing_if = "sashiko_terrain::TerrainLayout::empty")]
    pub scene: sashiko_terrain::TerrainLayout,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substrate: Option<[String; 3]>,
    #[serde(default = "default_palette")]
    pub palette: sashiko_terrain::GroundPalette,
    pub format: u32,
    pub recipe: TerrainRecipe,
    pub layers: Vec<TerrainLayer>,
    pub rivers: Option<RiverSettings>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerrainOperation {
    Rocks { edit: granite::RockEdit },
    Add { layer: u64, name: String },
    Duplicate { layer: u64, copy: u64, name: String },
    Delete { layer: u64 },
    Move { layer: u64, index: usize },
    Rename { layer: u64, name: String },
    Lock { layer: u64, locked: bool },
    Enable { layer: u64, enabled: bool },
    Opacity { layer: u64, value: f32 },
    Mask { layer: u64, mask: Option<BrushPath> },
    Draw { layer: u64, stroke: TerrainStroke },
    Remove { layer: u64, stroke: u64 },
    Replace { layer: u64, stroke: TerrainStroke },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TerrainAddress {
    RockRule(u32),
    Rock(u64),
    Guide(u64),
    Reserve(u64),
    Strata(u64),
    Layer(u64),
    Stroke(u64, u64),
    Elevation([usize; 2]),
    Material([usize; 2]),
    Soil([usize; 2]),
}

impl TerrainOperation {
    /// Review conflicts are spatial even for two independently named layers.
    pub fn writes(&self, grid: TerrainGrid, limit: usize) -> io::Result<Vec<TerrainAddress>> {
        use TerrainAddress as A;
        use TerrainOperation::*;
        if limit == 0 {
            return Err(invalid("terrain review selection exceeds address limit"));
        }
        let (layer, stroke) = match self {
            Rocks { edit } => return Ok(vec![edit.address()]),
            Draw { layer, stroke } | Replace { layer, stroke } => (*layer, stroke),
            Remove { layer, stroke } => return Ok(vec![A::Stroke(*layer, *stroke)]),
            Duplicate { copy, .. } => return Ok(vec![A::Layer(*copy)]),
            Add { layer, .. }
            | Delete { layer }
            | Rename { layer, .. }
            | Lock { layer, .. }
            | Enable { layer, .. }
            | Mask { layer, .. }
            | Move { layer, .. }
            | Opacity { layer, .. } => return Ok(vec![A::Layer(*layer)]),
        };
        stroke.validate(grid)?;
        let mut keys = vec![A::Stroke(layer, stroke.id)];
        let path = edit::Path::new(&stroke.area);
        let dims = grid.dimensions();
        let lo = grid
            .lattice(path.lo)
            .map(|v| (v as usize).saturating_sub(1));
        let hi = grid
            .lattice(path.hi)
            .map(|v| (v as usize).saturating_add(1));
        for z in lo[1]..=hi[1].min(dims[1] - 1) {
            for x in lo[0]..=hi[0].min(dims[0] - 1) {
                let p = [x, z];
                if path.hit(grid.world(p)).is_none() {
                    continue;
                }
                use TerrainEffect::*;
                match stroke.effect {
                    Raise { .. } | Lower { .. } | Smooth | Flatten { .. } => {
                        keys.push(A::Elevation(p))
                    }
                    Soil { .. } => keys.push(A::Soil(p)),
                    GroundCover { .. } | Paint { .. } => keys.push(A::Material(p)),
                    _ => keys.extend([A::Elevation(p), A::Material(p), A::Soil(p)]),
                }
                if keys.len() > limit {
                    return Err(invalid("terrain review selection exceeds address limit"));
                }
            }
        }
        Ok(keys)
    }
}

pub fn default_palette() -> sashiko_terrain::GroundPalette {
    serde_json::from_str(include_str!(
        "../../../../crates/sashiko-terrain/src/palette.json"
    ))
    .expect("valid built-in preset")
}
impl TerrainDocument {
    /// Base stage of the project graph. This includes relief from the
    /// document's joint field before erosion, without baking any placement.
    pub fn generate_base(&self) -> io::Result<TerrainSnapshot> {
        if let Some(settings) = &self.bedrock {
            settings.validate()?;
        }
        self.recipe
            .generate_tracked(self.bedrock.as_ref())
            .map(|(bed, _, _)| bed)
    }

    pub fn new(recipe: TerrainRecipe) -> Self {
        Self {
            bedrock: None,
            scene: Default::default(),
            substrate: None,
            format: TERRAIN_FORMAT,
            palette: default_palette(),
            recipe,
            layers: Vec::new(),
            rivers: None,
        }
    }
    pub fn validate(&self) -> io::Result<()> {
        self.recipe.validate()?;
        self.check_layers()
    }
    pub(crate) fn check_layers(&self) -> io::Result<()> {
        if let Some(settings) = &self.bedrock {
            settings.validate()?;
            settings.validate_patches(self.recipe.grid)?;
            if let Some(rocks) = &settings.rocks {
                rocks.validate(self.recipe.grid)?;
            }
        }
        self.scene.validate(self.recipe.grid).map_err(invalid)?;
        if self
            .substrate
            .as_ref()
            .is_some_and(|a| a.iter().any(|i| !sashiko_terrain::valid_asset_id(i)))
        {
            return Err(invalid("invalid substrate ID"));
        }
        sashiko_terrain::GroundMaterial::validate(&self.palette).map_err(invalid)?;
        if let Some(settings) = self.rivers {
            settings.validate(self.recipe.grid)?;
        }
        if self.format != TERRAIN_FORMAT || self.layers.len() > 128 {
            return Err(invalid("unsupported terrain document or too many layers"));
        }
        let mut ids = BTreeSet::new();
        let mut points = 0;
        let mut smooth = 0;
        let grid = self.recipe.grid;
        for layer in &self.layers {
            if layer.id == 0
                || !ids.insert(layer.id)
                || layer.name.trim().is_empty()
                || layer.name.len() > 256
                || !(0. ..=1.).contains(&layer.opacity)
            {
                return Err(invalid("invalid or duplicate terrain layer"));
            }
            if let Some(m) = &layer.mask {
                m.validate(grid)?;
                points += m.points.len();
            }
            let mut strokes = BTreeSet::new();
            for stroke in &layer.strokes {
                if let TerrainEffect::GroundCover {
                    style: Some(id), ..
                } = &stroke.effect
                    && !self.palette.iter().any(|m| m.id == *id)
                {
                    return Err(invalid("painted ground material is missing from palette"));
                }
                if stroke.id == 0 || !strokes.insert(stroke.id) {
                    return Err(invalid("invalid or duplicate terrain stroke"));
                }
                stroke.validate(grid)?;
                points += stroke.area.points.len();
                smooth += usize::from(matches!(stroke.effect, TerrainEffect::Smooth));
            }
            if points > 262_144 || smooth > 256 {
                return Err(invalid("terrain document exceeds edit budget"));
            }
        }
        Ok(())
    }

    /// Execute a complete proposal on a private copy. Any invalid operation
    /// leaves both the original document and the published surface intact.
    pub fn apply(&self, actions: &[TerrainOperation]) -> io::Result<Self> {
        let mut next = self.clone();
        for action in actions {
            next.apply_one(action)?;
        }
        next.check_layers()?;
        Ok(next)
    }
    fn apply_one(&mut self, action: &TerrainOperation) -> io::Result<()> {
        use TerrainOperation::*;
        let id = match action {
            Rocks { edit } => return edit.apply(self.bedrock.get_or_insert_default()),
            Add { layer, name } => {
                if self.layers.len() >= 128 || self.layers.iter().any(|l| l.id == *layer) {
                    return Err(invalid("cannot add layer"));
                }
                self.layers.push(TerrainLayer::new(*layer, name));
                return Ok(());
            }
            Duplicate { layer, .. }
            | Delete { layer }
            | Move { layer, .. }
            | Rename { layer, .. }
            | Lock { layer, .. }
            | Enable { layer, .. }
            | Opacity { layer, .. }
            | Mask { layer, .. }
            | Draw { layer, .. }
            | Remove { layer, .. }
            | Replace { layer, .. } => *layer,
        };
        let index = self
            .layers
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| invalid("missing terrain layer"))?;
        let source = &mut self.layers[index];
        if source.locked && !matches!(action, Lock { .. } | Duplicate { .. }) {
            return Err(invalid("terrain layer is locked"));
        }
        match action {
            Rocks { .. } | Add { .. } => unreachable!(),
            Duplicate { copy, name, .. } => {
                let mut layer = source.clone();
                layer.id = *copy;
                layer.name = name.clone();
                layer.locked = false;
                if self.layers.len() >= 128 || self.layers.iter().any(|l| l.id == *copy) {
                    return Err(invalid("cannot duplicate layer"));
                }
                self.layers.insert(index + 1, layer);
            }
            Delete { .. } => {
                self.layers.remove(index);
            }
            Move { index: target, .. } => {
                if *target >= self.layers.len() {
                    return Err(invalid("terrain layer index out of range"));
                }
                let layer = self.layers.remove(index);
                self.layers.insert(*target, layer);
            }
            Rename { name, .. } => source.name = name.clone(),
            Lock { locked, .. } => source.locked = *locked,
            Enable { enabled, .. } => source.enabled = *enabled,
            Opacity { value, .. } => source.opacity = *value,
            Mask { mask, .. } => source.mask = mask.clone(),
            Draw { stroke, .. } => {
                if source.strokes.iter().any(|s| s.id == stroke.id) {
                    return Err(invalid("duplicate terrain stroke"));
                }
                source.strokes.push(stroke.clone());
            }
            Remove { stroke, .. } => {
                let i = source
                    .strokes
                    .iter()
                    .position(|s| s.id == *stroke)
                    .ok_or_else(|| invalid("missing terrain stroke"))?;
                source.strokes.remove(i);
            }
            Replace { stroke, .. } => {
                let s = source
                    .strokes
                    .iter_mut()
                    .find(|s| s.id == stroke.id)
                    .ok_or_else(|| invalid("missing terrain stroke"))?;
                *s = stroke.clone();
            }
        }
        Ok(())
    }
}
