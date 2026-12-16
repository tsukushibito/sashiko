//! Editable Japanese cedar recipes for a temperate stand. These start from
//! the same sugi design as an isolated tree. They change growth, not the
//! positions of vertices on a finished model.
use super::{Curve, Design, Habitat, Preset, Segment, StemForm};
use crate::Error;

/// The clearing is an exposed tree. Margin, closed canopy and crowded
/// stand follow progressively shorter live crowns. See the stand data in
/// docs/design/open-world-action.md for the calibration and its limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SugiStand {
    Clearing,
    Margin,
    Closed,
    Dense,
}

impl SugiStand {
    pub const ALL: [Self; 4] = [Self::Clearing, Self::Margin, Self::Closed, Self::Dense];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clearing => "sugi-clearing",
            Self::Margin => "sugi-margin",
            Self::Closed => "sugi-closed",
            Self::Dense => "sugi-dense",
        }
    }

    pub fn habitat(self) -> Habitat {
        match self {
            Self::Clearing => Habitat::Open,
            Self::Margin => Habitat::Edge,
            Self::Closed | Self::Dense => Habitat::Forest,
        }
    }

    /// Simulation years are growth steps, not empirical stand ages. The
    /// first retained whorl is set in years because the extension curve is
    /// non-linear. Pipe thickness compensates for fewer surviving shoots.
    pub fn design(self) -> Result<Design, Error> {
        let mut d = Preset::Sugi.design()?;
        let (spacing, first, lateral, pipe, span, angle) = match self {
            Self::Clearing => (7., 8, 0.40, 0.0042, 0.72, 81.),
            Self::Margin => (4.81, 19, 0.41, 0.0050, 0.71, 81.),
            Self::Closed => (3.06, 21, 0.47, 0.0063, 0.66, 80.),
            Self::Dense => (2.46, 26, 0.47, 0.0076, 0.61, 79.),
        };
        d.environment.habitat = self.habitat();
        d.environment.neighbour_distance_m = spacing;
        d.growth.age = if self == Self::Margin { 48 } else { 42 };
        d.growth.voxel_m = 0.235;
        let p = &mut d.species;
        p.name = match self {
            Self::Clearing => "スギ・空き地",
            Self::Margin => "スギ・林縁",
            Self::Closed => "スギ・林内",
            Self::Dense => "スギ・過密林",
        }
        .into();
        p.stem_form = StemForm::Sugi;
        p.bark_tile_m = 1.55;
        p.maturity = 48;
        p.extension_m = Curve([0.30, 0.78, 0.69, 0.52, 0.32]);
        p.first_branch = first;
        p.lateral_buds = 7;
        p.crookedness = 0.026;
        p.lateral_scale = lateral;
        p.twig_radius_m = pipe;
        p.leaf_span_m = span;
        p.angle_deg = angle;
        p.leaf_density = 2.2;
        p.shade_tolerance = 0.94;
        Ok(d)
    }
}

/// Relative stem curve for sugi, Nagahama & Kondoh (2014), Table 2,
/// all surveyed trees. Normalize the fitted radius at breast height to
/// preserve each tree's pipe-model girth. Leave very young trees alone.
pub(super) fn taper(segments: &mut [Segment], tip_radius: f32) {
    const BREAST: f32 = 1.2;
    let stem = segments.iter().filter(|s| s.order == 0);
    let Some(top) = stem.clone().next_back() else {
        return;
    };
    let length = top.tip.y() - BREAST;
    if length <= BREAST {
        return;
    }
    let Some(at_breast) = stem.clone().find(|s| s.tip.y() >= BREAST) else {
        return;
    };
    let radius = at_breast.radius;
    let curve = |x: f32| x * (1.0168 + x * (-0.9764 + 0.4585 * x));
    for s in segments
        .iter_mut()
        .filter(|s| s.order == 0 && s.tip.y() >= BREAST)
    {
        let x = 1. - (s.tip.y() - BREAST) / length;
        s.radius = (radius * curve(x) / curve(1.))
            .max(tip_radius)
            .min(s.radius);
    }
}
