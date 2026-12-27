//! Sliders, editable numbers and curve handles share the same quantization.
use crate::Document;
use sashiko_vegetation_cook::{
    Vec3,
    herb::{HerbDesign, HerbKind, Parameter},
    tree::{limits, pine, woodland},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Form,
    Foliage,
    Site,
    Curves,
}
impl Tab {
    pub fn fields(self) -> &'static [Field] {
        use Field::*;
        match self {
            Self::Form => &[
                Age,
                Maturity,
                First,
                Buds,
                Angle,
                Divergence,
                Lateral,
                Ramification,
            ],
            Self::Foliage => &[
                Density,
                Span,
                Radius,
                Bark,
                Crooked,
                Flexibility,
                Gravity,
                Shade,
            ],
            Self::Site => &[Distance, Azimuth, Elevation, Light, Voxel],
            Self::Curves => &[],
        }
    }
}

#[derive(Clone, Copy)]
pub struct Range {
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub precision: usize,
}
impl Range {
    fn new(label: &'static str, [min, max]: [f32; 2], precision: usize) -> Self {
        Self {
            label,
            min,
            max,
            precision,
        }
    }

    pub fn ratio(self, v: f32) -> f32 {
        ((v - self.min) / (self.max - self.min)).clamp(0., 1.)
    }
    pub fn value(self, ratio: f32) -> f32 {
        let scale = 10f32.powi(self.precision as i32);
        ((self.min + ratio.clamp(0., 1.) * (self.max - self.min)) * scale).round() / scale
    }
}

// Keep each scalar's path, range and display metadata on one line. Seeds use
// lossless u64 input. Sun controls edit angles while preserving vector length.
macro_rules! fields {
    ($( $id:ident, $parent:ident.$key:ident, $label:literal, $limits:ident, $precision:literal; )*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Field {
            Pine(pine::Parameter),
            Woodland(woodland::Control, woodland::Species),
            $($id,)*
            Azimuth, Elevation, Extension(usize), Control(usize), Herb(Parameter,HerbKind),Grass(sashiko_vegetation_cook::grass::Control,usize,bool),GrassLod(sashiko_vegetation_cook::grass::lod::Knob,usize),
        }
        impl Field {
            pub fn range(self) -> Range {
                match self {
                    Self::Pine(p) => pine_range(p),
                    Self::Woodland(k,s)=>{let(label,range,n)=k.range(s); Range::new(label,range,n)},
                    $( Self::$id => Range::new($label, limits::$limits, $precision), )*
                    Self::GrassLod(f,i)=>{let(l,a,b,n)=f.range(i);Range::new(l,[a,b],n)},Self::Herb(f,k)=>herb_range(f,k),Self::Grass(f,i,susuki)=>{let(l,a,b,n)=f.range(i,susuki);Range::new(l,[a,b],n)},
                    Self::Azimuth => Range::new("太陽の方位角  °", [-180., 180.], 1),
                    Self::Elevation => Range::new("太陽の仰角  °", [0.1, 90.], 1),
                    Self::Extension(_) => Range::new("年伸長量  m", limits::EXTENSION_M, 2),
                    Self::Control(_) => Range::new("頂芽優勢", limits::APICAL_CONTROL, 2),
                }
            }
            pub fn read(self, doc: &Document) -> f32 {
                let d=match (self,doc){
                    (Self::Pine(p),Document::Pine(d)) => return p.value(d),
                    (Self::Woodland(k,_),Document::Woodland(d))=> return *k.slot(&mut d.clone()),
                    (Self::GrassLod(f,i),Document::Grass(d))=>return f.for_design(d,i),(Self::Grass(f,i,_),Document::Grass(d))=>return f.read(d,i),(Self::Herb(f,_),Document::Herb(d))=>return f.read(d),
                    (_,Document::Tree(t))=>t,
                    _=>return 0.,
                };
                let sun = d.environment.sun;
                match self {
                    $( Self::$id => d.$parent.$key as f32, )*
                    Self::Woodland(..)|Self::Pine(..)|Self::GrassLod(..)|Self::Grass(..)|Self::Herb(..)=>0.,
                    Self::Extension(i) => d.species.extension_m.0[i],
                    Self::Control(i) => d.species.apical_control.0[i],
                    Self::Elevation => sun.y().atan2(sun.x().hypot(sun.z())).to_degrees(),
                    Self::Azimuth => sun.z().atan2(sun.x()).to_degrees(),
                }
            }
            pub fn set(self, doc: &mut Document, v: f32) -> crate::Result<()> {
                let range = self.range();
                if !(range.min..=range.max).contains(&v) || range.precision == 0 && v.fract() != 0. {
                    return Err(format!("{}  {} ～ {}", range.label, range.min, range.max).into());
                }
                let mismatch="選択した項目は別の植物用です";
                let d=match (self,&mut *doc){
                    (Self::Pine(p),Document::Pine(d)) => return Ok(p.set(d,v)?),
                    (Self::Woodland(k,s),Document::Woodland(d)) if s==d.species=>{*k.slot(d)=v;return Ok(())},
                    (Self::GrassLod(f,i),Document::Grass(d))=>{*f.slot(&mut d.lod[i])=Some(v);return Ok(())},(Self::Grass(f,i,_),Document::Grass(d))=>{f.set(d,i,v);return Ok(())},(Self::Herb(f,_),Document::Herb(d))=>{ f.set(d,v)?;return Ok(()) },
                    (_,Document::Tree(d))=>d,
                    _=>return Err(mismatch.into())
                };
                match self {
                    Self::Woodland(..)|Self::Pine(..)|Self::GrassLod(..)|Self::Grass(..)|Self::Herb(..)=>return Err(mismatch.into()),
                    $( Self::$id => d.$parent.$key = v as _, )*
                    Self::Extension(i) => d.species.extension_m.0[i] = v,
                    Self::Control(i) => d.species.apical_control.0[i] = v,
                    Self::Elevation | Self::Azimuth => {
                        let sun=d.environment.sun;
                        let angle=|f|if self==f{v}else if f==Self::Azimuth{sun.z().atan2(sun.x()).to_degrees()}else{sun.y().atan2(sun.x().hypot(sun.z())).to_degrees()};
                        let (sa, ca) = angle(Self::Azimuth).to_radians().sin_cos();
                        let (se, ce) = angle(Self::Elevation).to_radians().sin_cos();
                        d.environment.sun = Vec3::new(ce.abs() * ca, se, ce.abs() * sa) * d.environment.sun.length();
                    }
                }
                Ok(())
            }
        }
    }
}

fn pine_range(p: pine::Parameter) -> Range {
    use pine::Parameter::*;
    let (name, n) = match p {
        Height => ("主幹の高さ  m", 2),
        Diameter => ("胸高直径  cm", 1),
        Lean => ("幹の傾き  m", 2),
        Bend => ("幹と枝の曲がり", 2),
        Spread => ("枝張りの目安  m", 1),
        Base => ("生枝の開始高比", 3),
        Flare => ("根の広がり", 2),
        Ramification => ("枝分かれ", 2),
        Layering => ("枝の張り出しと垂れ", 2),
        Scaffold => ("主幹と大枝の発達", 2),
        Density => ("針葉密度", 2),
        Length => ("針葉長  cm", 1),
        Old => ("古葉の褐変", 3),
        Cones => ("松かさの量", 2),
    };
    Range::new(name, p.range(), n)
}

fields! {
    Age, growth.age, "樹齢  年", AGE, 0;
    Maturity, species.maturity, "成熟まで  年", MATURITY, 0;
    First, species.first_branch, "分枝開始  年", FIRST_BRANCH, 0;
    Buds, species.lateral_buds, "側芽数", LATERAL_BUDS, 0;
    Angle, species.angle_deg, "分枝角  °", ANGLE_DEG, 1;
    Divergence, species.divergence_deg, "開度  °", DIVERGENCE_DEG, 1;
    Lateral, species.lateral_scale, "側枝の伸長率", LATERAL_SCALE, 2;
    Ramification, species.ramification, "分枝率", RAMIFICATION, 2;
    Density, species.leaf_density, "葉の密度", LEAF_DENSITY, 2;
    Span, species.leaf_span_m, "葉群の幅  m", LEAF_SPAN_M, 2;
    Radius, species.twig_radius_m, "小枝の半径  m", TWIG_RADIUS_M, 4;
    Bark, species.bark_tile_m, "樹皮の反復長  m", BARK_TILE_M, 2;
    Crooked, species.crookedness, "枝のゆらぎ", CROOKEDNESS, 2;
    Flexibility, species.flexibility, "たわみ", FLEXIBILITY, 2;
    Gravity, species.gravitropism, "屈地性", GRAVITROPISM, 2;
    Shade, species.shade_tolerance, "耐陰性", SHADE_TOLERANCE, 2;
    Distance, environment.neighbour_distance_m, "隣木との距離  m", NEIGHBOUR_DISTANCE_M, 1;
    Light, species.phototropism, "屈光性", PHOTOTROPISM, 2;
    Voxel, growth.voxel_m, "空間セル幅  m", VOXEL_M, 2;
}

pub fn herb_fields(d: &HerbDesign) -> impl Iterator<Item = Field> + '_ {
    Parameter::ALL
        .iter()
        .copied()
        .filter(|p| p.applies(d.herb))
        .map(|p| Field::Herb(p, d.herb))
}
fn herb_range(field: Parameter, kind: HerbKind) -> Range {
    use Parameter::*;
    let label = match field {
        Height => "草丈  m",
        Spread => "広がり  m",
        Width => "葉幅  m",
        Shoots => "株あたりの軸数",
        Petals => "花弁数",
        Arch => "葉の反り",
        Maturity => "成熟度",
        Senescence => "枯れ葉の割合",
        Bloom => "開花度",
        Twist => "ねじれ",
    };
    Range::new(label, field.range(kind), field.precision())
}
