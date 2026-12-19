//! Same input and receiver layout for QA, interactive use and profiling.
use super::*;
use ambience::Sound;
use sashiko::{
    environment::water::{Receiver, Response, SurfaceWater, WaterGrid},
    rain::{Patch, Puddles, Rain, RainContact, RainSettings, RainSurface, WetMaterial},
};

pub(super) const NORMAL_EXTENT: [u32; 2] = [512, 384];
pub(super) const FRAMES: u32 = 241;
pub(super) const GROUND: Patch = Patch {
    center: Vec2::new(0., -0.5),
    size: Vec2::new(15.5, 11.5),
};
pub(super) const RECEIVERS: [usize; 6] = [2, 3, 4, 10, 11, 12];
const PROBE: Vec2 = Vec2::new(-2., 2.8);
const SHELTER: Vec2 = Vec2::new(-4., -1.5);

pub(super) fn response(i: usize) -> (f32, f32) {
    match i {
        3 => (0.52, 0.18),
        11 | 12 => (0.76, 0.22),
        4 | 10 => (0.59, 0.34),
        _ => (0.43, 0.31),
    }
}
pub(super) fn surface(i: usize, dry: [f32; 3]) -> WetMaterial {
    let (darken, roughness) = response(i);
    WetMaterial {
        dry,
        wet: dry.map(|x| x * darken),
        dry_roughness: 0.72,
        wet_roughness: roughness,
    }
}

pub(super) fn covered(p: Vec2) -> bool {
    (p.x() + 4.).abs() <= 2.3 && (p.y() + 1.6).abs() <= 2.1
}

pub(super) fn basin(p: Vec2) -> f32 {
    let bowl = |x: f32, z: f32, w: f32, h: f32| {
        let a = (p.x() - x) / w;
        let b = (p.y() - z) / h;
        (1_f32 - a * a - b * b).max(0.)
    };
    if covered(p) || p.x().abs() < 1.1 {
        return 0.;
    }
    let floor = bowl(-2.25, 2.7, 1.32, 1.13)
        .max(bowl(-1.81, 3.72, 0.66, 0.85) * 0.82)
        .max(bowl(-3.35, 2.15, 0.9, 0.52) * 0.55)
        .max(bowl(2.7, 3.1, 1.33, 1.4))
        .max(bowl(1.68, 2.6, 0.6, 1.22) * 0.8)
        .max(bowl(1.63, 4.1, 0.58, 0.38) * 0.28)
        .max(bowl(-1.8, -1.4, 0.7, 1.46) * 0.65);
    let shoulder =
        0.23 * (p.x() * 7. + p.y() * 5.).sin() + 0.13 * (p.x() * 3.8 - p.y() * 6.5).cos();
    (floor * 1.42 - 0.14 + shoulder * (1. - floor)).clamp(0., floor * 2.)
}

pub(super) fn time(i: u32) -> u64 {
    // Freeze the rain band while the last drops fall and the rings fade.
    // Frames 173 and 205 share water depths, camera jitter and lighting.
    u64::from(i.min(112) * 5 + i.saturating_sub(204) * 360) * SECOND
}

pub(super) fn forecast(manual: bool) -> Result<Environment> {
    let key = |i, rain_mm_h, cloud_cover, wind, gust_mps| Keyframe {
        at: time(i),
        weather: Weather {
            rain_mm_h,
            cloud_cover,
            cloud_base_m: 50.,
            cloud_depth_m: 34.,
            humidity: 0.46 + 0.49 * cloud_cover,
            temperature_c: 26. - 9. * cloud_cover,
            extinction_per_m: 0.0005 + 0.004 * cloud_cover,
            wind: Vec2::new(wind, 0.24 * wind),
            gust_mps,
            turbulence_mps: 0.22 * gust_mps,
            ..Default::default()
        },
    };
    let mut settings = Settings {
        site: Site {
            latitude_deg: -35.5,
            ..Default::default()
        },
        ..Default::default()
    };
    if manual {
        return Ok(Environment::new(settings, [key(0, 18., 0.86, 3.5, 2.)])?);
    }
    settings.rain_band = Some(RainBand {
        origin: Vec2::new(-14., 0.),
        velocity: Vec2::new(0.05, 0.),
        half_width_m: 28.,
        extra_cover: 0.12,
    });
    Ok(Environment::new(
        settings,
        [
            key(0, 0., 0., 0., 0.),
            key(16, 0., 0., 0., 0.),
            key(36, 14., 0.63, 1., 0.5),
            key(56, 23., 0.84, 4., 2.),
            key(90, 21., 0.78, -2., 1.),
            key(112, 0., 0.64, 2., 0.5),
            key(224, 0., 0., 0., 0.),
        ],
    )?)
}

// Highest opaque surface at each sample, rasterized from the fixture's actual
// triangles once. This includes the top of the shelter, stones and tree crowns.
const SIDE: usize = 512;
const SCALE: f32 = 16.;
struct Heights(Box<[f32]>);
impl Heights {
    fn new(triangles: &[[[f32; 3]; 3]]) -> Self {
        let mut map = vec![0_f32; SIDE * SIDE];
        for face in triangles {
            let [a, b, c] =
                face.map(|[x, y, z]| Vec3::new((x + 16.) * SCALE, y, (z + 16.) * SCALE));
            let u = b - a;
            let v = c - a;
            let det = u.x() * v.z() - u.z() * v.x();
            if det.abs() < 1e-6 {
                continue;
            }
            let span = |x: f32, y: f32, z: f32| {
                x.min(y).min(z).floor() as usize..(x.max(y).max(z).ceil() as usize).min(SIDE)
            };
            for z in span(a.z(), b.z(), c.z()) {
                for x in span(a.x(), b.x(), c.x()) {
                    let dx = x as f32 + 0.5 - a.x();
                    let dz = z as f32 + 0.5 - a.z();
                    let s = (dx * v.z() - dz * v.x()) / det;
                    let t = (dz * u.x() - dx * u.z()) / det;
                    if s >= 0. && t >= 0. && s + t <= 1. {
                        let h = &mut map[z * SIDE + x];
                        *h = h.max(a.y() + s * u.y() + t * v.y());
                    }
                }
            }
        }
        Self(map.into_boxed_slice())
    }
    fn trace(&self, a: Vec3, b: Vec3) -> Option<Vec3> {
        let index = |x: f32| (((x + 16.) * SCALE) as usize).min(SIDE - 1);
        let h = self.0[index(b.z()) * SIDE + index(b.x())];
        if b.y() > h {
            return None;
        }
        // A slanted segment crossing the side of an obstacle ends at the edge.
        let fraction = ((a.y() - h) / (a.y() - b.y())).clamp(0., 1.);
        Some(a + (b - a) * fraction)
    }
}

pub(super) struct Storm {
    grid: WaterGrid,
    puddles: Puddles,
    heights: Heights,
    receivers: [SurfaceWater; 6],
    pub(super) drops: Rain,
    pub(super) sound: Sound,
    weather: u64,
    ticks: u64,
    pub(super) speed: u64,
    pub(super) intensity: f32,
    pub(super) ssr: bool,
}

impl Storm {
    pub(super) fn new(
        snapshot: &Snapshot,
        puddles: Puddles,
        geometry: &geometry::Geometry,
        options: &Options,
        quality: bool,
    ) -> Result<Self> {
        let grid = WaterGrid::new(snapshot, Vec2::new(-7.8, -6.5), 0.4, [40, 31], |p| {
            (
                0.,
                Receiver {
                    exposure: if covered(p) { 0. } else { 1. },
                    basin_mm: basin(p),
                    ..Receiver::open(Response::SOIL)
                },
            )
        })?;
        let water = |response| SurfaceWater::new(Receiver::open(response));
        Ok(Self {
            grid,
            puddles,
            heights: Heights::new(&geometry.triangles),
            receivers: [
                water(Response::SOIL)?,
                water(Response::ROCK)?,
                water(Response::ROCK)?,
                water(Response::SOIL)?,
                water(Response::LEAF)?,
                water(Response::GRASS)?,
            ],
            drops: Rain::with_settings(
                Patch {
                    center: Vec2::new(0., 0.),
                    size: Vec2::new(12., 12.),
                },
                // Keep the slowest resolved class and spray inside the 60
                // dry ticks that precede the matched ring-only capture.
                5.05,
                42,
                RainSettings {
                    roof: Some((3.04, [-6.3, -3.7, -1.7, 0.5])),
                    ..Default::default()
                },
            )?,
            sound: Sound::new(options.interactive && !options.mute)?,
            weather: snapshot.time.weather,
            ticks: 0,
            speed: 60,
            intensity: 18.,
            ssr: !quality && !options.no_ssr && !options.rain_indirect,
        })
    }

    pub(super) fn reset(&mut self, time: Time) {
        self.weather = time.weather;
        self.ticks = time.wind / (SECOND / 60);
        self.grid.reset(self.weather);
        self.drops.reset();
        self.puddles.clear();
        for w in &mut self.receivers {
            w.reset();
        }
    }

    pub(super) fn update(
        &mut self,
        s: &Snapshot,
        light: &sky::SkyFrame,
        materials: &mut Materials,
        objects: &[RenderObject],
        camera: u8,
    ) -> Result<()> {
        let elapsed = s
            .time
            .weather
            .checked_sub(self.weather)
            .ok_or("rain clock rewound")?;
        let grid = sashiko::profiling::zone("rain_grid");
        self.grid.advance(s)?;
        drop(grid);
        self.weather = s.time.weather;
        let probe_positions = [
            [0., 0., 2.],
            [-2.1, 0.75, 0.95],
            [-4., 3., -1.6],
            [4., 2., -2.],
            [4., 4., -2.],
            [-3., 0.3, 1.],
        ];
        for ((r, &i), p) in self
            .receivers
            .iter_mut()
            .zip(&RECEIVERS)
            .zip(probe_positions)
        {
            r.advance(s.sample(p.into()), s.sun.direction.y(), elapsed);
            WetMaterial::set(materials, objects[i].material, r.wetness())?;
        }
        let level = light.sky_lux / std::f32::consts::PI;
        let now = s.time.wind / (SECOND / 60);
        // Manual time steps are capped at 100 ms by the host.
        if now < self.ticks || now - self.ticks > 7 {
            return Err("rain tick discontinuity".into());
        }
        let impacts = sashiko::profiling::zone("rain_drops");
        for _ in self.ticks..now {
            self.puddles.tick();
            self.drops.tick(
                s,
                level,
                |a, b| {
                    let point = self.heights.trace(a, b)?;
                    let xz = Vec2::new(point.x(), point.z());
                    let wet = self.grid.wetness(xz).unwrap_or_default();
                    let floor = point.y().abs() < 0.001;
                    let depth = if floor { wet.pool_mm * 0.001 } else { 0. };
                    let surface = if depth > 0.00002 {
                        RainSurface::Pool
                    } else if floor {
                        RainSurface::Soil
                    } else if point.y() > 1. && !covered(xz) {
                        RainSurface::Leaf
                    } else {
                        RainSurface::Rock
                    };
                    Some(RainContact {
                        surface,
                        film: wet.film,
                        depth_m: depth,
                        ..RainContact::at(point)
                    })
                },
                |hit| {
                    let c = hit.contact;
                    if c.surface == RainSurface::Pool {
                        self.puddles
                            .impact(Vec2::new(c.point.x(), c.point.z()), &self.grid);
                    }
                },
            )?;
        }
        self.ticks = now;
        drop(impacts);
        let maps = sashiko::profiling::zone("rain_maps");
        self.puddles.update(materials, &self.grid)?;
        drop(maps);
        let _mix = sashiko::profiling::zone("audio");
        let listener = Vec3::from(super::camera(camera)?.eye());
        self.sound.update(s.sample(listener).ambience(
            if covered(Vec2::new(listener.x(), listener.z())) {
                0.
            } else {
                1.
            },
        ))?;
        Ok(())
    }
    pub(super) fn stage_reflectance(
        &self,
        probes: &mut WindowProbes,
        materials: &mut Materials,
        enabled: bool,
    ) -> Result<()> {
        // Grass cards do not participate in the static ray scene.
        let factors: [f32; RECEIVERS.len() - 1] = std::array::from_fn(|i| {
            let amount = self.receivers[i].wetness().film;
            1. - amount * (1. - response(RECEIVERS[i]).0)
        });
        probes.set_wetness(enabled, self.puddles.mask(materials)?, &factors)
    }
    pub(super) fn probe(&self) -> sashiko::environment::water::Wetness {
        self.grid.wetness(PROBE).unwrap()
    }
    pub(super) fn observation(&self) -> serde_json::Value {
        let stats = self.drops.stats();
        let probe = self.probe();
        json!({"film":probe.film, "pool_mm":probe.pool_mm, "shelter":self.grid.wetness(SHELTER).unwrap().film,
            "receivers":self.receivers.map(|r|r.wetness().film),
            "drops":stats.falling,"hits":stats.hits,"splashes":stats.splashing,
            "ripples":self.puddles.active_rings(),"rejected":stats.rejected,
            "gains":self.sound.levels,"rms":self.sound.rms,"faults":self.sound.faults(),
            "ssr":self.ssr})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_routes_share_every_tick_and_only_cut_at_the_wrap() {
        for tick in 1..=FRAMES + 1 {
            let a = scenario("env-rain", tick);
            assert!(!a.gi && !a.wet_gi);
            assert_eq!(a.cut, tick == 1 || tick > FRAMES);
            for route in ["env-rain-gi-fixed", "env-rain-gi"] {
                let b = scenario(route, tick);
                assert!(b.gi);
                assert_eq!(b.wet_gi, route == "env-rain-gi");
                assert_eq!(b.camera, a.camera);
                assert_eq!(b.time, a.time);
                assert_eq!(b.exposure, a.exposure);
                assert_eq!(b.cut, a.cut);
            }
        }
    }

    #[test]
    fn manual_shelter_and_reset_follow_the_same_scene_geometry() -> Result<()> {
        let mut meshes = Meshes::new(MeshCapacity {
            meshes: LABELS.len(),
            retired_mesh_versions: 0,
        })?;
        let mut materials = Materials::default();
        let mut objects = Vec::new();
        let mut geo = geometry::create(&mut meshes, &mut materials, &mut objects, true)?;
        let environment = forecast(true)?;
        let mut time = scenario("env-rain", 1).time;
        let mut storm = Storm::new(
            &environment.snapshot(time),
            geo.puddles.take().unwrap(),
            &geo,
            &Options {
                interactive: true,
                mute: true,
                ..Default::default()
            },
            false,
        )?;
        let [x, _, z] = camera(5)?.eye();
        let shelter = Vec2::new(x, z);
        assert!(covered(shelter));
        let roof = storm
            .heights
            .trace(Vec3::new(x, 6., z), Vec3::new(x, 0., z))
            .unwrap();
        assert!((roof.y() - 3.04).abs() < 0.001);
        let sky = sky::Sky::default().prepare()?;
        time.weather += 180 * SECOND;
        time.wind += SECOND / 10;
        let s = environment.snapshot(time);
        let light = sky.at(&s);
        storm.update(&s, &light, &mut materials, &objects, 4)?;
        let open = storm.sound.levels;
        let water = storm.probe();
        let drops = storm.drops.stats();
        assert!(water.pool_mm > 0. && drops.falling > 0);
        assert_eq!(storm.grid.wetness(shelter).unwrap().film, 0.);
        assert!(storm.puddles.impact(PROBE, &storm.grid));
        storm.update(&s, &light, &mut materials, &objects, 5)?;
        assert_eq!(storm.drops.stats(), drops);
        assert_eq!(storm.probe(), water);
        for (under, outside) in storm.sound.levels.into_iter().zip(open) {
            assert!(under > 0. && under < outside);
        }
        storm.reset(time);
        storm.update(&s, &light, &mut materials, &objects, 4)?;
        assert_eq!(storm.probe().film, 0.);
        assert_eq!(storm.drops.stats(), Default::default());
        assert_eq!(storm.puddles.active_rings(), 0);
        assert!(storm.receivers.iter().all(|r| r.water_mm() == 0.));
        Ok(())
    }
}
