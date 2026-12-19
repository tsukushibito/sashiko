//! The same one-based tick selects the same geometry for QA, replay and profiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    Motion,
    Cut,
    Lod,
    Shadow,
    Environment(&'static str),
}

pub const ROUTES: &[&str] = &[
    "motion",
    "cut",
    "lod",
    "shadow",
    "env-cycle",
    "env-weather",
    "env-rain",
    "env-rain-gi-fixed",
    "env-rain-gi",
    "env-night",
    "env-moon",
    "env-moons",
    "env-stars",
    "env-galaxy",
    "env-wind",
    "env-gi",
];

impl std::str::FromStr for Scene {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "motion" => Ok(Self::Motion),
            "cut" => Ok(Self::Cut),
            "lod" => Ok(Self::Lod),
            "shadow" => Ok(Self::Shadow),
            _ => ROUTES
                .iter()
                .copied()
                .find(|r| *r == name)
                .map(Self::Environment)
                .ok_or("unknown frame scene"),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Sample {
    pub offset: f32,
    pub eye: f32,
    pub cut: bool,
    pub fine: u8,
    pub sun: f32,
}

impl Scene {
    pub fn rain(self) -> bool {
        matches!(
            self,
            Self::Environment("env-rain" | "env-rain-gi" | "env-rain-gi-fixed")
        )
    }
    pub fn probes(self) -> bool {
        matches!(
            self,
            Self::Environment("env-gi" | "env-rain-gi" | "env-rain-gi-fixed")
        )
    }

    pub fn sample(self, tick: u32) -> Sample {
        // Triangle wave. Repeat without introducing a discontinuity at the wrap.
        let phase = (tick - 1) % 8;
        let position = phase.min(8 - phase) as f32 * 0.5 - 1.;
        Sample {
            offset: if self == Self::Motion {
                0.32 * position
            } else {
                0.
            },
            eye: if self == Self::Cut && phase >= 4 {
                0.35
            } else {
                0.
            },
            cut: self == Self::Cut && tick > 1 && phase.is_multiple_of(4),
            fine: if self == Self::Lod {
                [255, 191, 127, 64, 0, 64, 127, 191][phase as usize]
            } else {
                255
            },
            sun: if self == Self::Shadow {
                0.8 * position
            } else {
                0.25
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    #[test]
    fn each_route_is_independently_selectable_with_matching_inputs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();
        let project: toml::Table = toml::from_str(&read("sashiko.toml")).unwrap();
        let qa = project["qa"]["scenarios"].as_table().unwrap();
        let profile = project["profile"]["presets"].as_table().unwrap();
        assert_eq!(qa.len(), ROUTES.len());
        assert_eq!(profile.len(), ROUTES.len() + 5);
        for &route in ROUTES {
            let s: sashiko_qa_core::Scenario =
                toml::from_str(&read(qa[route].as_str().unwrap())).unwrap();
            s.validate().unwrap();
            assert_eq!(s.game, project["name"].as_str().unwrap());
            assert_eq!(s.route, route);
            let plan: toml::Table =
                toml::from_str(&read(profile[route].as_str().unwrap())).unwrap();
            assert_eq!(plan["args"][0].as_str(), Some("--scene"));
            assert_eq!(plan["args"][1].as_str(), Some(route));
            let scene: Scene = route.parse().unwrap();
            assert_eq!(scene.rain(), route.starts_with("env-rain"));
            assert_eq!(scene.probes(), route.contains("-gi"));
            if scene.rain() {
                assert_eq!(s.frames, 241);
            }
            if matches!(scene, Scene::Environment(_)) {
                assert!(s.frames >= 48);
                continue;
            }
            assert!(
                s.save
                    .iter()
                    .any(|&[a, b]| (a..b).any(|n| scene.sample(n) != scene.sample(n + 1)))
            );
        }
    }

    #[test]
    fn only_the_selected_signal_changes() {
        for tick in 1..=16 {
            let fixed = Scene::Cut.sample(1);
            let motion = Scene::Motion.sample(tick);
            assert_eq!(
                Sample {
                    offset: 0.,
                    ..motion
                },
                fixed
            );
            let lod = Scene::Lod.sample(tick);
            assert_eq!(Sample { fine: 255, ..lod }, fixed);
            let shadow = Scene::Shadow.sample(tick);
            assert_eq!(
                Sample {
                    sun: 0.25,
                    ..shadow
                },
                fixed
            );
            let camera = Scene::Cut.sample(tick);
            assert_eq!(camera.cut, matches!(tick, 5 | 9 | 13));
            assert_eq!(
                Sample {
                    eye: 0.,
                    cut: false,
                    ..camera
                },
                fixed
            );
        }
        assert_eq!(Scene::Lod.sample(1).fine, 255);
        assert_eq!(Scene::Lod.sample(5).fine, 0);
        assert!("missing".parse::<Scene>().is_err());
    }
}
