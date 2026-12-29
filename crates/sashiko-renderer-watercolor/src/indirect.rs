use sashiko_renderer::core::graph::GraphError;

/// Use the wash diagnostic with isolated light outputs.
#[derive(Clone, Copy, Default)]
pub enum BounceView {
    #[default]
    Painting,
    Contribution,
    Irradiance,
}
/// Two linear hemisphere colors.
#[derive(Clone, Copy, Default)]
pub struct Indirect {
    pub(crate) ambient: [f32; 9],
    pub(crate) response: [f32; 3],
    pub(crate) rows: [f32; 6],
}
impl Indirect {
    /// Optional interior falloff, local tint for hemisphere lighting, and
    /// an ambient component to replace. A zero falloff disables the volume.
    pub fn ambient(
        mut self,
        center: [f32; 3],
        half: [f32; 3],
        falloff: f32,
        local: f32,
        replace: f32,
    ) -> Result<Self, GraphError> {
        let inv = half.map(f32::recip);
        if !center.iter().all(|v| v.is_finite())
            || !inv.iter().all(|v| v.is_finite() && *v > 0.)
            || ![falloff, local, replace]
                .iter()
                .all(|v| (0.0..=1.).contains(v))
        {
            return Err(GraphError::invalid_input("invalid ambient volume"));
        }
        self.ambient = [
            center[0], center[1], center[2], inv[0], inv[1], inv[2], falloff, local, replace,
        ];
        Ok(self)
    }
    /// Optional horizontal supports for an unbounded hemisphere pair.
    /// Reduce ground reflection and low-facing local tint with distance.
    pub fn ground_levels(mut self, levels: [f32; 3], reach: f32) -> Result<Self, GraphError> {
        if !levels.iter().all(|x| x.is_finite())
            || self.ambient[6] != 0.
            || !reach.recip().is_normal()
            || reach <= 0.
        {
            return Err(GraphError::invalid_input("invalid indirect support planes"));
        }
        self.ambient[..3].copy_from_slice(&levels);
        self.ambient[3] = -1.;
        self.ambient[4] = reach.recip();
        Ok(self)
    }
    /// Diffuse response gain, shoulder and diagnostic output.
    pub fn exposed(
        mut self,
        gain: f32,
        softness: f32,
        view: BounceView,
    ) -> Result<Self, GraphError> {
        if !gain.is_finite() || gain < 0. || !(0.0..=1.).contains(&softness) {
            return Err(GraphError::invalid_input("invalid bounce response"));
        }
        self.response = [gain, softness, view as u8 as f32];
        Ok(self)
    }
    pub fn hemispheres(sky: [f32; 3], ground: [f32; 3]) -> Result<Self, GraphError> {
        let rows = [sky[0], sky[1], sky[2], ground[0], ground[1], ground[2]];
        if !rows.iter().all(|v| (0.0..=1.).contains(v)) {
            return Err(GraphError::invalid_input("invalid indirect color"));
        }
        Ok(Self {
            rows,
            ambient: [0.; 9],
            response: [1., 0., 0.],
        })
    }
}

#[test]
fn hemisphere_and_support_validation() {
    assert!(Indirect::hemispheres([f32::NAN; 3], [0.; 3]).is_err());
    let h = Indirect::hemispheres([0.2; 3], [0.1; 3]).unwrap();
    assert!(h.ground_levels([0.; 3], 0.).is_err());
    assert!(h.exposed(1., 1.1, BounceView::Painting).is_err());
    let room = h.ambient([0.; 3], [1.; 3], 0.4, 0.1, 0.).unwrap();
    assert!(room.ground_levels([0.; 3], 1.).is_err());
    let floor = h.ground_levels([0., 2., 4.], 0.5).unwrap();
    assert_eq!(floor.ambient[4], 2.);
}
