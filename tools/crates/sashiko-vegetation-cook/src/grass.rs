//! Editable botanical references. Positions in metres. No dependency on the game's LOD catalog.
mod growth;
pub mod leaf;
pub mod lod;
mod mesh;
use crate::Error;
pub use growth::{Axis, GrassSkeleton, Part, Site, distribute, grow, grow_sites};
pub use mesh::{GrassReference, Joint, Section, tessellate, tessellate_with};
pub use sashiko_vegetation::grass::interaction::GrassResponse;
use serde::{Deserialize, Serialize};

pub const FIBRE: &str = "b231877c0e8c3eb6006102f3178cb506b84c5e8b8f002dc5ed66954c879431ca";
pub const PRESETS: [&str; 10] = [
    "noshiba",
    "chigaya",
    "turf",
    "cogon",
    "mixed-grass",
    "trail",
    "plumes",
    "susuki",
    "susuki-summer",
    "susuki-autumn",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Plot {
    Noshiba,
    Chigaya,
    Susuki,
    Stand,
}

/// Phenology of an existing silvergrass crown. Switching seasons must not
/// reseed its placement, blades or the source design's flowering controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Season {
    Summer,
    Autumn,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plant {
    pub id: String,
    pub revision: u64,
    pub seed: u64,
    /// The taller channel can grow either cogon or a silvergrass crown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub susuki: Option<Season>,
    pub fibre: String,
    pub length: f32,
    pub width: f32,
    pub arch: f32,
    pub twist: f32,
    pub fold: f32,
    pub internode: f32,
    pub nodes: f32,
    pub stiffness: f32,
    pub maturity: f32,
    pub straw: f32,
    pub injury: f32,
    pub bloom: f32,
    pub plume: f32,
    /// Lateral opening of the silk on a mature cogon spike.
    #[serde(default, skip_serializing_if = "neutral")]
    pub loft: f32,
    pub silk: f32,
    pub pigment: f32,
    /// Yellow-green colour of new growth. Does not recolour dry blades,
    /// pale basal tissue, stems or seed heads.
    #[serde(default, skip_serializing_if = "neutral")]
    pub fresh: f32,
    pub veins: f32,
    pub transmission: f32,
    pub roughness: f32,
}
fn neutral(x: &f32) -> bool {
    *x == 0.
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrassStandDesign {
    pub side: f32,
    pub density: f32,
    pub ratio: f32,
    pub scale: f32,
    pub edge: f32,
    pub gaps: f32,
    pub variation: f32,
    pub track: f32,
    pub offset: f32,
    pub direction: f32,
    pub pressure: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrassDesign {
    pub plot: Plot,
    pub seed: u64,
    pub plants: [Plant; 2],
    pub stand: GrassStandDesign,
    #[serde(
        default = "GrassResponse::presets",
        skip_serializing_if = "GrassResponse::standard"
    )]
    pub response: [GrassResponse; 2],
    #[serde(default, skip_serializing_if = "lod::automatic")]
    pub lod: [lod::Settings; 6],
}
impl GrassStandDesign {
    // Signed distance across the trampled strip, in plot coordinates.
    fn track_distance(&self, x: f32, z: f32) -> f32 {
        let angle = self.direction.to_radians();
        x * angle.cos() - z * angle.sin() - self.offset
    }
    fn pressure_at(&self, x: f32, z: f32, jitter: f32) -> f32 {
        let offset = (self.track_distance(x, z) + jitter).abs();
        self.pressure * ((self.track * 0.5 - offset) / (0.025 + self.track * 0.21)).clamp(0., 1.)
    }
}

impl GrassDesign {
    pub fn preset(name: &str) -> Option<Self> {
        if !PRESETS.contains(&name) {
            return None;
        }
        let season = match name {
            "susuki" | "susuki-summer" => Some(Season::Summer),
            "susuki-autumn" => Some(Season::Autumn),
            _ => None,
        };
        let plants = std::array::from_fn(|i| {
            let c = i == 1;
            let mut p = Plant {
                id: PRESETS[i].into(),
                susuki: None,
                revision: 1,
                seed: 42,
                fibre: FIBRE.into(),
                length: if c { 0.455 } else { 0.082 },
                width: if c { 0.009 } else { 0.0035 },
                arch: if c { 0.54 } else { 0.38 },
                twist: 0.47,
                fold: 0.38,
                internode: 0.024,
                nodes: 4.,
                stiffness: if c { 0.32 } else { 0.78 },
                maturity: 0.83,
                straw: 0.18,
                injury: 0.24,
                bloom: if c && name == "plumes" { 0.33 } else { 0. },
                plume: 0.134,
                loft: 0.,
                silk: 0.8,
                pigment: 1.,
                fresh: 0.,
                veins: 0.62,
                transmission: 0.61,
                roughness: 0.57,
            };
            if c && season.is_some() {
                p = Plant {
                    id: "susuki".into(),
                    susuki: season,
                    length: 0.60,
                    width: 0.015,
                    arch: 0.72,
                    twist: 0.54,
                    fold: 0.44,
                    nodes: 6.,
                    internode: 0.048,
                    stiffness: 0.46,
                    maturity: 0.94,
                    straw: 0.14,
                    bloom: 0.64,
                    plume: 0.25,
                    veins: 0.87,
                    ..p
                };
            }
            p
        });
        Some(Self {
            plot: match name {
                "noshiba" => Plot::Noshiba,
                "chigaya" => Plot::Chigaya,
                "susuki" => Plot::Susuki,
                _ => Plot::Stand,
            },
            seed: 42,
            plants,
            lod: Default::default(),
            response: GrassResponse::presets(),
            stand: GrassStandDesign {
                side: match name {
                    "mixed-grass" | "trail" | "plumes" | "susuki-summer" | "susuki-autumn" => 4.,
                    _ => 1.,
                },
                density: 1.,
                ratio: match name {
                    "turf" => 0.,
                    "cogon" | "susuki" | "susuki-summer" | "susuki-autumn" => 1.,
                    "plumes" => 0.78,
                    _ => 0.39,
                },
                scale: 0.57,
                edge: 0.34,
                gaps: 0.08,
                variation: 0.48,
                track: if name == "trail" { 0.64 } else { 0. },
                offset: 0.,
                direction: 12.,
                pressure: 0.84,
            },
        })
    }
    pub fn single(&self) -> Option<usize> {
        match self.plot {
            Plot::Stand => None,
            Plot::Noshiba => Some(0),
            Plot::Chigaya | Plot::Susuki => Some(1),
        }
    }
    pub fn name(&self) -> &'static str {
        match self.plot {
            Plot::Stand => "grass-stand",
            Plot::Noshiba => "noshiba",
            Plot::Chigaya => "chigaya",
            Plot::Susuki => "susuki",
        }
    }
    pub fn season(&self) -> Option<Season> {
        self.plants[1].susuki
    }
    pub fn set_season(&mut self, season: Season) -> Result<(), Error> {
        let current = self.plants[1]
            .susuki
            .as_mut()
            .ok_or(Error::Invalid("expected silvergrass"))?;
        *current = season;
        Ok(())
    }
    pub fn validate(&self) -> Result<(), Error> {
        if self.plants[0].susuki.is_some()
            || (self.plot != Plot::Stand && (self.plot == Plot::Susuki) != self.season().is_some())
        {
            return Err(Error::Invalid("grass species"));
        }
        if self.response.iter().any(|r| !r.valid()) {
            return Err(Error::Invalid("grass response"));
        }
        for (l, s) in self.lod.iter().enumerate() {
            s.validate(l)?;
        }
        for (i, p) in self.plants.iter().enumerate() {
            if p.fibre != FIBRE
                || p.revision == 0
                || p.id.len() > 63
                || !p.id.starts_with(|c: char| c.is_ascii_lowercase())
                || !p.id.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'-' | b'_')
                })
            {
                return Err(Error::Invalid("grass source"));
            }
            for &f in Control::ALL {
                let (_, lo, hi, n) = f.range(i, self.season().is_some());
                let x = f.read(self, i);
                if !(lo..=hi).contains(&x) || n == 0 && x.fract() != 0. {
                    return Err(Error::Invalid("grass parameter"));
                }
            }
        }
        Ok(())
    }
}
macro_rules! controls {
 ($($key:ident $field:ident $name:literal $lo:expr,$hi:expr,$n:literal;)* | $($sk:ident $sf:ident $sn:literal $sl:literal,$sh:literal,$sp:literal;)*)=>{
 #[derive(Clone,Copy,Debug,PartialEq,Eq)]
 pub enum Control{$($key,)*$($sk,)*}
 impl Control{
 pub const ALL:&'static[Self]=&[$(Self::$key,)*$(Self::$sk,)*];
 pub fn read(self,d:&GrassDesign,i:usize)->f32{match self{$(Self::$key=>d.plants[i].$field,)*$(Self::$sk=>d.stand.$sf,)*}}
 pub fn set(self,d:&mut GrassDesign,i:usize,x:f32){match self{$(Self::$key=>d.plants[i].$field=x,)*$(Self::$sk=>d.stand.$sf=x,)*}}
 fn base_range(self,i:usize)->(&'static str,f32,f32,usize){match self{$(Self::$key=>($name,$lo[i],$hi[i],$n),)*$(Self::$sk=>($sn,$sl,$sh,$sp),)*}}
 }
 }
}
controls! {
 Length length "葉長  m" [0.025,0.15],[0.15,0.75],3;
 Width width "葉幅  m" [0.0015,0.004],[0.007,0.018],4;
 Arch arch "垂れ方" [0.;2],[1.;2],2;
 Twist twist "ねじれ" [0.;2],[1.;2],2;
 Fold fold "葉の巻き込み" [0.;2],[1.;2],2;
 Nodes nodes "節の数" [2.;2],[7.;2],0;
 Internode internode "節間距離  m" [0.012;2],[0.065;2],3;
 Stiffness stiffness "硬さ" [0.;2],[1.;2],2;
 Maturity maturity "成熟度" [0.;2],[1.;2],2;
 Straw straw "枯れ葉" [0.;2],[1.;2],2;
 Injury injury "葉先の傷み" [0.;2],[1.;2],2;
 Bloom bloom "出穂率" [0.;2],[1.;2],2;
 Plume plume "穂の長さ  m" [0.06;2],[0.22;2],3;
 Loft loft "穂の膨らみ" [0.;2],[1.;2],2;
 Silk silk "綿毛の密度" [0.;2],[1.;2],2;
 Pigment pigment "色の濃さ" [0.6;2],[1.4;2],2;
 Fresh fresh "若草色" [0.;2],[1.;2],2;
 Veins veins "葉脈の強さ" [0.;2],[1.;2],2;
 Transmission transmission "透過" [0.;2],[1.;2],2;
 Roughness roughness "粗さ" [0.22;2],[0.95;2],2;
 |
 Side side "一辺  m" 1.,4.,0;
 Density density "密度" 0.25,1.5,2;
 Ratio ratio "チガヤの割合" 0.,1.,2;
 Scale scale "塊の大きさ  m" 0.1,2.,2;
 Edge edge "境界のぼかし" 0.,1.,2;
 Gaps gaps "地面の露出" 0.,0.65,2;
 Variation variation "生育の地域差" 0.,1.,2;
 Track track "踏み跡の幅  m" 0.,1.5,2;
 Offset offset "中心からの位置  m" -2.,2.,2;
 Direction direction "方向  °" -90.,90.,1;
 Pressure pressure "踏圧" 0.,1.,2;
}
impl Control {
    pub fn range(self, i: usize, susuki: bool) -> (&'static str, f32, f32, usize) {
        match self {
            Self::Ratio if susuki => ("ススキの割合", 0., 1., 2),
            Self::Nodes if susuki && i == 1 => ("株あたりの茎数", 2., 10., 0),
            Self::Length if susuki && i == 1 => ("葉長  m", 0.4, 1.10, 3),
            Self::Width if susuki && i == 1 => ("葉幅  m", 0.006, 0.022, 4),
            Self::Plume if susuki && i == 1 => ("穂の長さ  m", 0.15, 0.4, 3),
            _ => self.base_range(i),
        }
    }
}
#[cfg(test)]
mod tests;
