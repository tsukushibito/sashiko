#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Brush {
    Raise,
    Lower,
    Smooth,
    Level,
    Rock,
    Soil,
    Grass,
    Restore,
    Road,
    River,
}
impl Brush {
    pub const ALL: [Self; 10] = [
        Self::Raise,
        Self::Lower,
        Self::Smooth,
        Self::Level,
        Self::Rock,
        Self::Soil,
        Self::Grass,
        Self::Restore,
        Self::Road,
        Self::River,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Raise => "盛り土",
            Self::Lower => "掘る",
            Self::Smooth => "ならす",
            Self::Level => "平坦化",
            Self::Rock => "岩肌",
            Self::Soil => "土",
            Self::Grass => "草地",
            Self::Restore => "復元",
            Self::Road => "道",
            Self::River => "川",
        }
    }
    pub fn draw(
        self,
        cook: &TerrainCook,
        layer: u64,
        points: &[[f32; 2]],
        radius: f32,
        power: f32,
    ) -> Result<TerrainOperation> {
        let l = cook
            .document()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .ok_or("編集する層を選択してください")?;
        if l.locked || !l.enabled {
            return Err("この層は非表示またはロック中です".into());
        }
        let id = l
            .strokes
            .iter()
            .map(|s| s.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("ストロークが多すぎます")?;
        let line = matches!(self, Self::Road | Self::River);
        if points.len() < if line { 2 } else { 1 } {
            return Err("始点から終点までドラッグしてください".into());
        }
        let height = |p| cook.surface().height(p).ok_or("地形の外です");
        let effect = match self {
            Self::Raise => TerrainEffect::Raise { metres: power },
            Self::Lower => TerrainEffect::Lower { metres: power },
            Self::Smooth => TerrainEffect::Smooth,
            Self::Level => TerrainEffect::Flatten {
                elevation: height(points[0])?,
            },
            Self::Restore => TerrainEffect::Restore,
            Self::Rock => TerrainEffect::Paint {
                material: [255, 0, 0, 0],
            },
            Self::Grass => TerrainEffect::GroundCover {
                style: Some(cook.document().palette[0].id.clone()),
                strength: 1.,
            },
            Self::Soil => TerrainEffect::Paint {
                material: [0, 220, 0, 35],
            },
            Self::Road => {
                let first = height(points[0])?;
                let last = height(*points.last().unwrap())?;
                let elevations = (0..points.len())
                    .map(|i| first + (last - first) * i as f32 / (points.len() - 1) as f32)
                    .collect();
                TerrainEffect::Road { elevations, grading: None }
            }
            Self::River => {
                let mut levels = Vec::with_capacity(points.len());
                let mut h = f32::MAX;
                for p in points {
                    h = h.min(height(*p)? - 0.04);
                    levels.push(h);
                }
                TerrainEffect::River {
                    levels,
                    depth: power.into(),
                    speed: 0.84.into(),
                }
            }
        };
        let area = BrushPath {
            points: points.to_vec(),
            radius,
            core: if line { 0.42 } else { 0.12 },
            spline: line,
        };
        Ok(TerrainOperation::Draw {
            layer,
            stroke: TerrainStroke { id, area, effect },
        })
    }
}

pub const STEP: u16 = 30;
pub fn water(cook: &TerrainCook, ground: &Ground) -> Result<TerrainWater> {
    let base = Digest::of(&serde_json::to_vec(cook.document())?);
    ground.water(base.to_bytes(), STEP)
}

pub fn weather(rain: f32, wind: f32) -> Weather {
    let wet = (rain / 25.).min(1.);
    Weather {
        temperature_c: 22. - 6. * wet,
        humidity: 0.37 + 0.58 * wet,
        cloud_cover: 0.32 + 0.61 * wet,
        rain_mm_h: rain,
        cloud_base_m: 76.,
        cloud_depth_m: 42.,
        extinction_per_m: 0.00185 + 0.0023 * wet,
        wind: Vec2::new(wind, wind * 0.2),
        gust_mps: wind.abs() * 0.4,
        turbulence_mps: wind.abs() * 0.25,
        ..Weather::default()
    }
}
