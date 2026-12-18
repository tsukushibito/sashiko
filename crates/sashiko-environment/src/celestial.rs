use crate::DAY;
use sashiko_math::Vec3;
use std::f64::consts::TAU;

/// A 365-day solar year with the northward equinox on day 80.
/// Latitude is positive north. North rotates from -Z towards +X.
#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub latitude_deg: f64,
    pub north_deg: f64,
    pub axial_tilt_deg: f64,
}

impl Default for Site {
    fn default() -> Self {
        Self {
            latitude_deg: 0.,
            north_deg: 0.,
            axial_tilt_deg: 23.44,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sun {
    /// Unit vector towards the sun, also below the horizon.
    pub direction: Vec3,
    pub elevation_rad: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Orbit {
    latitude: (f64, f64),
    north: (f64, f64),
    tilt: f64,
}

impl Orbit {
    pub fn new(site: Site) -> Result<Self, &'static str> {
        if !(-90.0..=90.).contains(&site.latitude_deg)
            || !site.north_deg.is_finite()
            || !(-90.0..=90.).contains(&site.axial_tilt_deg)
        {
            return Err("invalid solar site");
        }
        Ok(Self {
            latitude: site.latitude_deg.to_radians().sin_cos(),
            north: (site.north_deg % 360.).to_radians().sin_cos(),
            tilt: site.axial_tilt_deg.to_radians().sin(),
        })
    }

    pub fn at(self, solar: u64) -> Sun {
        // Reduce integers before conversion, even for very old worlds.
        let year = (solar % (365 * DAY)) as f64 / DAY as f64;
        let sin_decl = self.tilt * ((year - 79.5) * (TAU / 365.)).sin();
        let cos_decl = (1. - sin_decl * sin_decl).max(0.).sqrt();
        let (s, c) = (TAU * ((solar % DAY) as f64 / DAY as f64 - 0.5)).sin_cos();
        let (lat_s, lat_c) = self.latitude;
        let east = -s * cos_decl;
        let up = lat_s * sin_decl + lat_c * cos_decl * c;
        let north = lat_c * sin_decl - lat_s * cos_decl * c;
        let (ns, nc) = self.north;
        Sun {
            direction: Vec3::new(
                (east * nc + north * ns) as f32,
                up as f32,
                (east * ns - north * nc) as f32,
            ),
            elevation_rad: up.clamp(-1., 1.).asin() as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equinox_axes_and_long_running_orbit() {
        let site = Site {
            axial_tilt_deg: 0.,
            ..Default::default()
        };
        let sun = Orbit::new(site).unwrap();
        for (index, expected) in [-Vec3::Y, Vec3::X, Vec3::Y, -Vec3::X]
            .into_iter()
            .enumerate()
        {
            let t = DAY * index as u64 / 4;
            assert!(sun.at(t).direction.distance_squared(expected) < 1e-10);
            assert_eq!(sun.at(t), sun.at(t + 365 * DAY * 1_000_000));
        }
        let east = Orbit::new(Site {
            north_deg: 90.,
            ..site
        })
        .unwrap()
        .at(DAY / 4);
        assert!(east.direction.distance_squared(Vec3::Z) < 1e-10);
        let pole = Orbit::new(Site {
            latitude_deg: 90.,
            ..Default::default()
        })
        .unwrap();
        assert!(pole.at(172 * DAY).elevation_rad > 0.40);
        assert!(pole.at(355 * DAY).elevation_rad < -0.40);
        assert!(
            Orbit::new(Site {
                latitude_deg: f64::NAN,
                ..site
            })
            .is_err()
        );
    }
}
