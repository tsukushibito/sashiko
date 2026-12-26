//! A molecular atmosphere with an exponential layer of dust or mist.
//! The scene's directional light supplies both the sky and the clouds.
use super::GraphError;

/// Daylight in a Y-up world, in metres. Zero elevation is the reference
/// surface for both density profiles. A zero aerosol density leaves clear air.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Atmosphere {
    extinction: f32,
    height: f32,
    albedo: [f32; 3],
}

impl Atmosphere {
    /// Aerosol extinction at y=0 (per metre), e-folding height (metres) and
    /// single-scattering albedo (linear RGB). The molecular profile is fixed.
    pub fn new(extinction: f32, height: f32, albedo: [f32; 3]) -> Result<Self, GraphError> {
        if !(0.0..=1.).contains(&extinction)
            || !(1.0..=10000.).contains(&height)
            || !albedo.iter().all(|v| (0.0..=1.).contains(v))
        {
            return Err(GraphError::invalid_input("invalid aerosol profile"));
        }
        Ok(Self {
            extinction,
            height,
            albedo,
        })
    }

    /// Interpolate local weather without blending two independently lit skies.
    pub fn blend(self, other: Self, weight: f32) -> Self {
        if weight.is_nan() || weight <= 0. {
            return self;
        }
        if weight >= 1. {
            return other;
        }
        let mix = |a: f32, b: f32| a + (b - a) * weight;
        Self {
            extinction: mix(self.extinction, other.extinction),
            height: mix(self.height, other.height),
            albedo: std::array::from_fn(|i| mix(self.albedo[i], other.albedo[i])),
        }
    }

    /// Factor the starting density out of both path integrals once per view.
    pub(crate) fn coefficients(self, elevation: f32) -> ([f32; 4], [f32; 2]) {
        let [r, g, b] = self.albedo;
        let altitude = elevation.max(0.);
        let local = self.extinction * (-altitude / self.height).exp();
        ([r, g, b, local], [self.height, (-altitude / 8000.).exp()])
    }

    /// Vertical molecular optical depth and an inexpensive diffuse sky fill.
    /// The scene sun already includes extinction to the ground. Undo a bounded
    /// column of that extinction for the upper atmosphere only.
    pub(crate) fn daylight(density: f32, sun_y: f32, direct: [f32; 3]) -> [[f32; 4]; 2] {
        let column = [0.0464, 0.1085, 0.265].map(|t| t * density);
        let mut incident = [0.; 4];
        let mut diffuse = [0.; 4];
        for i in 0..3 {
            let tau = column[i];
            incident[i] = direct[i] * (tau / sun_y.max(0.25)).exp();
            // Approximate the hemisphere by an effective oblique path and
            // include a small, neutral ground bounce.
            diffuse[i] = direct[i] * 0.09 + incident[i] * (1. - (-3. * tau).exp()) * 0.82;
        }
        [incident, diffuse]
    }
}

/// A horizontal cloud slab lit by the same sun as the terrain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudLayer {
    pub(crate) slab: [f32; 4],
    pub(crate) front: sashiko_environment::Front,
}

impl CloudLayer {
    /// Base and top elevations in metres, fractional coverage and extinction per metre.
    pub fn new([base, top]: [f32; 2], coverage: f32, extinction: f32) -> Result<Self, GraphError> {
        if !base.is_finite()
            || !(0.01..=1e6).contains(&(top - base))
            || !(0.0..=1.).contains(&coverage)
            || !extinction.is_finite()
            || extinction < 0.
        {
            return Err(GraphError::invalid_input("invalid cloud layer"));
        }
        Ok(Self {
            slab: [base, top, coverage, extinction],
            front: Default::default(),
        })
    }

    /// Add the moving band's extra coverage at each ray sample. Use the
    /// background coverage for the slab, not the value at the camera.
    pub fn with_front(mut self, front: sashiko_environment::Front) -> Self {
        self.front = front;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_air_and_aerosols_have_independent_scale_heights() {
        let clear = Atmosphere::new(0., 50., [1.; 3]).unwrap();
        let mist = Atmosphere::new(0.01, 50., [0.9; 3]).unwrap();
        let half = clear.blend(mist, 0.5);
        let (base, profile) = half.coefficients(0.);
        assert_eq!(base, [0.95, 0.95, 0.95, 0.005]);
        assert_eq!(profile, [50., 1.]);
        let (high, air) = half.coefficients(50.);
        assert!((high[3] * std::f32::consts::E - base[3]).abs() < 1e-7);
        assert!(air[1] < 1. && air[1] > 0.99);
        assert_eq!(half.coefficients(-20.), (base, profile));
        assert_eq!(clear.blend(mist, f32::NAN), clear);
        assert_eq!(clear.blend(mist, 2.), mist);
    }

    #[test]
    fn invalid_weather_is_rejected_at_construction() {
        for (density, height, color) in [
            (f32::NAN, 10., 0.),
            (-0.1, 10., 0.),
            (0., 0., 0.),
            (0., f32::INFINITY, 0.),
            (0., 10., 1.1),
            (0., 10., f32::NAN),
        ] {
            assert!(Atmosphere::new(density, height, [color; 3]).is_err());
        }
    }
}
