//! Small procedural outdoor fixture. QA and profiling share the same tick table.
use super::*;
use sashiko::{
    environment::{
        DAY, Environment, Keyframe, RainBand, SECOND, Settings, Site, Snapshot, Time, Weather, sky,
    },
    math::{Vec2, Vec3},
};
use sashiko_renderer_pbr::{
    ddgi::{DdgiSky, DdgiTracking, DdgiVolume, WindowProbeSchedule, WindowProbes},
    pbr::DdgiView,
};
use serde_json::json;
#[path = "../../../support/ambience.rs"]
mod ambience;
mod assets;
mod controls;
mod geometry;
mod rain;
pub(super) const LIGHT_HOLD: u32 = 192;
pub(super) const RAIN_FRAMES: u32 = rain::FRAMES;
pub(super) use controls::interactive;
pub(crate) use geometry::LABELS;
pub(super) use geometry::create;

pub(super) const EXTENT: [u32; 2] = [640, 360];
const START: u64 = 79 * DAY;
pub(super) fn camera(index: u8) -> Result<ViewInput> {
    let (x, y, z, pitch) = match index {
        1 => (0., 1.7, 7., 22_f32),
        2 => (-3.8, 1.4, 5., -6.),
        3 => (0., 1.5, 6., 53.),
        4 => (0., 1.32, 7., -9.),
        5 => (-4., 1.45, -2.25, -14.),
        _ => (0., 1.65, 7., 3.),
    };
    let (s, c) = pitch.to_radians().sin_cos();
    let f = 1.73;
    let near = 0.1;
    let far = 240.;
    let a = far / (far - near);
    let b = -a * near;
    // From the shelter look out through its open front, towards the pools.
    let facing = if index == 5 { -1. } else { 1. };
    let w = facing * c * z - s * y;
    Ok(ViewInput::new(
        [
            [facing * f * 9. / 16., 0., 0., 0.],
            [0., -f * c, s * a, s],
            [0., -facing * f * s, -facing * c * a, -facing * c],
            [
                -facing * x * f * 9. / 16.,
                f * (c * y + facing * s * z),
                w * a + b,
                w,
            ],
        ],
        [x, y, z],
        [0., s.into(), (-facing * c).into()],
        [near, far],
        Projection::Perspective,
    )?)
}

fn weather(route: &str) -> Result<Environment> {
    let key = |tick: u64, cover: f32, fog: f32, wind: f32, gust: f32| Keyframe {
        at: tick * SECOND / 60,
        weather: Weather {
            cloud_cover: cover,
            cloud_base_m: 50.,
            cloud_depth_m: 34.,
            extinction_per_m: fog,
            wind: Vec2::new(wind, 0.),
            gust_mps: gust,
            rain_mm_h: if cover > 0.75 { 15. } else { 0. },
            ..Default::default()
        },
    };
    let clear = key(0, 0., 0.0005, 1., 0.);
    let mut end = clear;
    end.at = 64 * SECOND / 60;
    let band = route == "env-weather";
    let track = match route {
        "env-weather" => vec![
            clear,
            key(16, 0.55, 0.003, 3., 0.),
            key(32, 0.8, 0.012, 6., 4.),
            key(48, 0.5, 0.027, 2., 0.),
            end,
        ],
        "env-wind" => vec![
            key(0, 0.3, 0.001, 0., 0.),
            key(16, 0.3, 0.001, 5., 0.),
            key(32, 0.3, 0.001, 8., 5.),
            key(48, 0.3, 0.001, -6., 3.),
            end,
        ],
        _ => vec![clear],
    };
    Ok(Environment::new(
        Settings {
            site: Site {
                latitude_deg: -35.5,
                ..Default::default()
            },
            rain_band: band.then_some(RainBand {
                origin: Vec2::new(-80., 0.),
                velocity: Vec2::new(150., 0.),
                half_width_m: 60.,
                extra_cover: 0.2,
            }),
            ..Default::default()
        },
        track,
    )?)
}
#[derive(Clone, Copy)]
struct State {
    time: Time,
    moons: [sky::MoonControl; 4],
    camera: u8,
    exposure: u8,
    fixed: f32,
    speed: f32,
    density: f32,
    galaxy: bool,
    wind: Option<f32>,
    cloud: Option<f32>,
    fog: Option<f32>,
    gi: bool,
    wet_gi: bool,
    cut: bool,
}
fn scenario(route: &'static str, n: u32) -> State {
    let i = (n - 1) % 65;
    let phase = i as f32 / 64.;
    let mut s = State {
        time: Time {
            solar: START + DAY / 2,
            weather: u64::from(i) * SECOND / 60,
            wind: u64::from(n - 1) * SECOND / 60,
        },
        moons: [sky::MoonControl::default(); 4],
        camera: 0,
        exposure: 2,
        fixed: -13.,
        speed: 1.,
        density: 1.,
        galaxy: true,
        wind: None,
        cloud: None,
        fog: None,
        gi: false,
        wet_gi: false,
        cut: i == 0,
    };
    match route {
        _ if Scene::Environment(route).rain() => {
            s.gi = Scene::Environment(route).probes();
            s.wet_gi = route == "env-rain-gi";
            let step = (n - 1) % rain::FRAMES;
            s.time.weather = rain::time(step);
            s.time.wind = u64::from(step) * SECOND / 60;
            s.camera = 4;
            s.speed = 6.;
            s.cut = step == 0;
        }
        "env-cycle" => {
            // First eight frames isolate low sun. Later holds reset exposure
            // on large time jumps, independent of wall time and presentation.
            let minutes = match i {
                0..=7 => 403 + i,
                8..=15 => 480,
                16..=23 => 720,
                24..=31 => 1032,
                32..=39 => 1080,
                40..=47 => 1110,
                48..=55 => 1320,
                56..=63 => 300,
                _ => 360,
            };
            s.time.solar = START + u64::from(minutes) * 60 * SECOND;
            s.cut |= i.is_multiple_of(8);
        }
        "env-night" => {
            s.time.solar = START;
            s.moons[0].visible = i >= 32;
            s.exposure = match i {
                0..=15 => 1,
                16..=47 => 2,
                _ => 0,
            };
            s.fixed = 4.;
            s.cut |= matches!(i, 16 | 32 | 48);
        }
        "env-moon" | "env-moons" | "env-stars" | "env-galaxy" => {
            s.time.solar = START;
            s.camera = 1;
            if matches!(route, "env-moon" | "env-moons") {
                s.fixed = 5.;
                s.exposure = 0;
            }
            if route == "env-moon" {
                s.moons[0].phase = Some(phase)
            }
            if route == "env-moons" {
                s.moons[1].size = 0.5 + phase * 1.5
            }
            if route == "env-stars" || route == "env-galaxy" {
                s.moons[0].visible = false;
                if route == "env-stars" {
                    s.density = phase
                }
            }
        }
        "env-gi" => {
            s.time.solar = START + 8 * 3600 * SECOND;
            s.gi = i >= 16;
            s.cut |= i == 16;
            s.exposure = 0;
        }
        _ => {}
    }
    s
}

pub(super) struct Lab {
    storm: Option<rain::Storm>,
    maps: assets::Maps,
    environment: Environment,
    state: State,
    snapshot: Snapshot,
    light: sky::SkyFrame,
    route: &'static str,
    tick: u32,
    probes: Option<WindowProbes>,
    pub(super) interactive: bool,
    indirect: bool,
    star_count: Option<usize>,
}
impl Lab {
    pub(super) fn new(
        renderer: &mut WindowRenderer,
        route: &'static str,
        file: &Path,
        mut geo: geometry::Geometry,
        assets: SceneAssets<'_>,
        options: &Options,
        quality: bool,
    ) -> Result<Self> {
        let maps = assets::Maps::new(renderer, file, options.star_count, &geo)?;
        let scene = Scene::Environment(route);
        let probes = if scene.probes() && WindowProbes::supported(renderer)? {
            let volume = DdgiVolume::new([-10., -4., -10.], [10., 4., 10.], [8, 4, 8])?;
            let tracking = DdgiTracking::new(volume, 64, None, true)?.with_rough_reflections();
            let ranges: [_; rain::RECEIVERS.len() - 1] =
                std::array::from_fn(|i| geo.faces[rain::RECEIVERS[i]].clone());
            let wet = (route == "env-rain-gi").then(|| sashiko_renderer_pbr::ddgi::WetLayout {
                extent: rain::NORMAL_EXTENT.map(|x| x / 4),
                center_xz: rain::GROUND.center.to_array(),
                size_xz: rain::GROUND.size.to_array(),
                ground: geo.faces[0].clone(),
                saturated_to_dry: rain::response(0).0,
                water_to_saturated: sashiko::rain::WATER_REFLECTANCE,
                groups: &ranges,
            });
            Some(WindowProbes::prepare_surfaces(
                renderer,
                assets,
                WindowProbeSchedule::progressive(tracking),
                &geo.triangles,
                geo.receivers,
                &geo.records,
                wet,
            )?)
        } else {
            None
        };
        if scene.rain() && scene.probes() && probes.is_none() && !options.interactive {
            return Err("DDGI unavailable: rain comparison requires hardware ray queries".into());
        }
        let environment = if scene.rain() {
            rain::forecast(options.interactive)?
        } else {
            weather(route)?
        };
        let state = scenario(route, 1);
        let snapshot = environment.snapshot(state.time);
        let light = maps.sky.at(&snapshot);
        let storm = geo
            .puddles
            .take()
            .map(|p| rain::Storm::new(&snapshot, p, &geo, options, quality))
            .transpose()?;
        Ok(Self {
            storm,
            maps,
            environment,
            state,
            snapshot,
            light,
            route,
            tick: 1,
            probes,
            interactive: options.interactive,
            indirect: options.rain_indirect,
            star_count: options.star_count,
        })
    }

    pub(super) fn update(
        &mut self,
        renderer: &mut WindowRenderer,
        n: u32,
        quality: bool,
        objects: &mut [RenderObject],
        materials: &mut Materials,
        post: &mut PostProcessProfile,
    ) -> Result<Sun> {
        self.tick = n;
        if self.indirect {
            // Keep sun, sky, cloud, camera, wind and exposure identical. Only
            // the water simulation advances between these consecutive holds.
            self.state = scenario(self.route, 1);
            self.state.cut = n == 1;
            self.state.exposure = 0;
            self.state.fixed = -12.;
        } else if !self.interactive {
            self.state = scenario(self.route, n)
        }
        let s = self.state;
        if s.cut {
            renderer.cut_camera(camera(s.camera)?)?;
            if let Some(p) = &mut self.probes {
                p.cut()
            }
        }
        self.snapshot = self.environment.snapshot(s.time);
        let mut light = self.maps.sky.preview(&self.snapshot, s.moons);
        if self.route == "env-galaxy" && !self.interactive {
            light.star_angle += ((n - 1) % 65) as f32 * 0.006
        }
        light.density = if self.star_count.is_some() {
            1.
        } else {
            s.density
        };
        light.show_bands = s.galaxy;
        self.light = light;
        if let Some(storm) = &mut self.storm {
            let _rain = sashiko::profiling::zone("rain_update");
            if !self.interactive && s.cut {
                storm.reset(s.time);
            }
            let rain_snapshot = self.indirect.then(|| {
                let step = match (n - 1) / LIGHT_HOLD {
                    0 => 0,
                    1 => 90,
                    _ => 240,
                };
                self.environment.snapshot(Time {
                    weather: rain::time(step),
                    ..s.time
                })
            });
            storm.update(
                rain_snapshot.as_ref().unwrap_or(&self.snapshot),
                &light,
                materials,
                objects,
                s.camera,
            )?;
            if self.route == "env-rain-gi"
                && s.gi
                && let Some(p) = &mut self.probes
            {
                storm.stage_reflectance(p, materials, s.wet_gi)?;
            }
        }
        let sun = Sun::from_lux(
            light.light_direction.to_array(),
            light.light_color,
            light.direct_lux,
        )?;
        self.maps.ibl.nits_per_unit = light.sky_lux;
        let exposure = PostProcessSettings {
            quality: if self.storm.is_some() {
                sashiko_renderer_pbr::passes::post::PostProcessQuality::High
            } else {
                Default::default()
            },
            auto_exposure: s.exposure != 0,
            exposure_ev: s.fixed,
            adaptation: [
                -15.75,
                if s.exposure == 1 { 4. } else { 9. },
                3. * s.speed,
                1.5 * s.speed,
            ],
            gtao: 0.5,
            ssr: if self.storm.as_ref().is_some_and(|r| r.ssr) {
                1.
            } else {
                0.
            },
            ..Default::default()
        };
        if s.cut {
            *post = PostProcessProfile::new(exposure, vec![])?
        }
        for (i, o) in objects.iter_mut().enumerate() {
            let mut transform = Transform::IDENTITY;
            if i >= 11 {
                let speed = self.snapshot.wind.sample(Vec3::new(4., 1., -2.)).x();
                let bend = speed.clamp(-12., 12.) * if i == 11 { 0.009 } else { 0.054 };
                transform =
                    Transform::new([[1., bend, 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])?;
            }
            if quality {
                transform = transform.with_capture_token(i as u32 + 1)?;
            }
            o.transform = transform;
        }
        Ok(sun)
    }
    pub(super) fn draw<'a>(
        &'a mut self,
        frame: &mut Frame<'_>,
        mut scene: SceneInput<'a>,
        sun: Sun,
    ) -> Result<()> {
        let w = self.snapshot.background;
        frame.set_sky(self.light, self.maps.atlas.snapshot())?;
        frame.set_atmosphere(temporal::Atmosphere::new(
            // The fixture's measured wet/dry pairs already include the storm
            // haze in their weather curve. Do not add the rain cross-section twice.
            w.extinction_per_m,
            23.,
            [0.92, 0.97, 1.],
        )?);
        frame.set_clouds(
            temporal::CloudLayer::new(
                [w.cloud_base_m, w.cloud_base_m + w.cloud_depth_m],
                w.cloud_cover,
                0.059,
            )?
            .with_front(self.snapshot.front),
            self.snapshot.cloud_offset_m.to_array(),
        )?;
        scene.environment = Some(&self.maps.ibl);
        if self.state.gi
            && let Some(p) = &mut self.probes
        {
            let sky = DdgiSky::UpperHemisphere([self.light.sky_lux / std::f32::consts::PI; 3]);
            scene = scene.with_ddgi(
                p.update(frame, sun, sky, self.tick.into())?,
                if self.indirect {
                    DdgiView::Indirect
                } else {
                    DdgiView::Shaded
                },
            );
        }
        if let (Some(storm), Some(atlas)) = (&mut self.storm, &self.maps.rain) {
            let graph = frame.graph();
            let texture = graph.import_image("VFX atlas", atlas.snapshot())?;
            let view = graph.image_view(texture, 0, 0)?;
            frame.draw_scene_vfx(scene, 1., storm.drops.layer(), view)?;
        } else {
            frame.draw_scene(scene, 1.)?;
        }
        Ok(())
    }
    pub(super) fn observation(&self) -> serde_json::Value {
        let l = self.light;
        let w = self.snapshot.sample(Vec3::ZERO);
        let s = self.state;
        let mut info = json!({"time":s.time,"solar_deg":l.sun.direction.y().asin().to_degrees(),"sun":l.sun.direction.to_array(),"direct_lux":l.direct_lux,"sky_lux":l.sky_lux,"cloud":w.weather.cloud_cover,"rain":w.weather.rain_mm_h,"fog":w.weather.extinction_per_m,"wind":w.velocity.to_array(),"moons":l.moons.map(|m|[m.direction.y(),m.diameter_rad,m.illuminated]),"stars":self.maps.sky.settings().stars.count,"density":l.density,"angle":l.star_angle,"exposure_mode":s.exposure,"ddgi":s.gi&&self.probes.is_some(),"cut":s.cut});
        if let Some(storm) = &self.storm {
            info["wet_gi"] = json!(s.gi && s.wet_gi && self.probes.is_some());
            info["storm"] = storm.observation();
        }
        info
    }
    pub(super) fn close(
        mut self,
        rt: &mut sashiko_renderer_pbr::core::runtime::Runtime,
    ) -> Result<()> {
        if let Some(p) = self.probes.take() {
            p.release(rt)?;
        }
        Ok(())
    }
}
