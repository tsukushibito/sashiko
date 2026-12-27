//! Shared camera, animation and watercolor controls.
use crate::still;
use sashiko_renderer_watercolor::{WatercolorSettings, WatercolorView};

pub const VIEWS: [(&str, WatercolorView); 8] = [
    ("painting", WatercolorView::Painting),
    ("wash", WatercolorView::Wash),
    ("controls", WatercolorView::Controls),
    ("depth", WatercolorView::Depth),
    ("bleed", WatercolorView::Bleed),
    ("edges", WatercolorView::Edges),
    ("paper", WatercolorView::Paper),
    ("shadows", WatercolorView::Shadows),
];

pub const EFFECTS: [&str; 10] = [
    "shadows",
    "dilution",
    "cangiante",
    "turbulence",
    "tremor",
    "bleeding",
    "edge",
    "distortion",
    "granulation",
    "roughness",
];
pub fn gain(settings: &mut WatercolorSettings, index: usize) -> &mut f32 {
    [
        &mut settings.shadows,
        &mut settings.dilution,
        &mut settings.cangiante,
        &mut settings.turbulence,
        &mut settings.tremor,
        &mut settings.bleeding,
        &mut settings.edge_darkening,
        &mut settings.distortion,
        &mut settings.granulation,
        &mut settings.roughness,
    ]
    .into_iter()
    .nth(index)
    .expect("effect index")
}

#[derive(Clone, Copy)]
pub struct State {
    pub orbit: [f32; 3],
    pub time: f32,
    pub settings: WatercolorSettings,
    pub pbr: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            orbit: still::ORBIT,
            time: 0.,
            settings: WatercolorSettings::default(),
            pbr: false,
        }
    }
}
