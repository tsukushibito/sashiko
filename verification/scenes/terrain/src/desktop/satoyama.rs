//! The stations are shared by the viewer, captures and GPU timing.
//! Camera cuts reset temporal history but never rebuild the scene.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, clap::ValueEnum)]
pub(super) enum View {
    Meadow,
    Oak,
    Bark,
    Granite,
    Trail,
    Crown,
    Woods,
    Verge,
    Cedar,
    Canopy,
    Approach,
    Walk,
    Flight,
    Gallery,
    Thicket,
    Path,
    Understory,
    Outlook,
    CedarTip,
    OakTravel,
    Valley,
    Ridge,
    Stream,
    Bridge,
    ForestRoad,
    Fields,
    Village,
    Downstream,
    Pool,
    Shallows,
    Rapids,
    Deck,
    StreamGallery,
    StreamRun,
    ValleyGallery,
    Trailhead,
    Footbridge,
    Confluence,
    Tributary,
    Switchback,
    GranitePass,
    Lookout,
    Headwaters,
    Cascade,
    Gully,
    MountainGallery,
}

pub(super) const MOUNTAIN: [View; 10] = [
    View::Trailhead,
    View::Footbridge,
    View::Confluence,
    View::Tributary,
    View::Switchback,
    View::GranitePass,
    View::Lookout,
    View::Headwaters,
    View::Cascade,
    View::Gully,
];

pub(super) const VALLEY: [View; lab::satoyama::valley::VIEWS] = [
    View::Valley,
    View::Ridge,
    View::Stream,
    View::Bridge,
    View::ForestRoad,
    View::Fields,
    View::Village,
    View::Downstream,
    View::Pool,
    View::Shallows,
    View::Rapids,
    View::Deck,
];
const STREAM: [View; 6] = [
    View::Stream,
    View::Shallows,
    View::Pool,
    View::Rapids,
    View::Bridge,
    View::Deck,
];
pub(super) const STATIONS: [View; 10] = [
    View::Meadow,
    View::Oak,
    View::Bark,
    View::Granite,
    View::Trail,
    View::Crown,
    View::Woods,
    View::Verge,
    View::Cedar,
    View::Canopy,
];
pub(super) const HOLD: u32 = 60;
impl View {
    pub(super) fn valley(self) -> bool {
        matches!(
            self,
            Self::ValleyGallery | Self::StreamGallery | Self::StreamRun | Self::MountainGallery
        ) || VALLEY.contains(&self)
            || MOUNTAIN.contains(&self)
    }
    pub(super) fn gallery_len(self) -> Option<usize> {
        match self {
            Self::Gallery => Some(STATIONS.len()),
            Self::ValleyGallery => Some(VALLEY.len() + 1),
            Self::StreamGallery => Some(STREAM.len()),
            Self::MountainGallery => Some(MOUNTAIN.len()),
            _ => None,
        }
    }
    pub(super) fn lens(self, ground: &Ground, tick: u32) -> Result<Lens> {
        let [x, z] = lab::satoyama::EYE;
        let [a, b] = lab::satoyama::OAK;
        let site = |x, z, h| -> Result<Vec3> {
            let y = ground
                .detail
                .height([x, z])
                .ok_or("camera outside woodland")?;
            Ok(Vec3::new(x, y + h, z))
        };
        let oak = site(a, b, 0.)?;
        let eye = site(x, z, 1.74)?;
        // Seamless loop. The walk and the flight include both directions
        // of each transition. The approach is a slower study for video.
        let phase = (tick - 1) % 600;
        let u = 0.5 - 0.5 * (phase as f32 * std::f32::consts::TAU / 600.).cos();
        let (p, q) = match self {
            Self::Meadow => (eye, eye + Vec3::new(0., 0.54, -20.)),
            Self::Oak => (site(a, b + 17., 1.76)?, oak + Vec3::Y * 6.3),
            Self::OakTravel => {
                // Keep the same open-grown oak framed from the last
                // crown volume to its individual leaves. Offset the
                // return leg so branches cross each other in projection.
                let angle = phase as f32 * std::f32::consts::TAU / 600.;
                let radius = 146. * (5.95_f32 / 146.).powf(u);
                let (dx, dz) = (0.11 + 0.26 * angle.sin()).sin_cos();
                let focus = oak + Vec3::Y * (6.25 + 1.95 * u);
                // Clear the uphill stand on both legs, then approach
                // the oak at branch height over the open meadow.
                let lift = radius * (0.064 + 0.0011 * radius);
                let from = focus + Vec3::new(radius * dx, lift, radius * dz);
                (from, focus)
            }
            Self::Bark => (site(a, b + 1.28, 1.69)?, oak + Vec3::Y * 1.8),
            Self::Crown => (oak + Vec3::new(1., 8., 6.), oak + Vec3::new(0., 8.6, 2.)),
            Self::Woods => (site(32., -39., 1.65)?, site(21., -79., 4.)?),
            Self::Verge => (site(4.6, -45.65, 1.25)?, site(5.1, -49., 1.25)?),
            Self::Cedar => (site(30., -45., 12.3)?, site(29., -95., 9.4)?),
            // The first tall cedar on the east bank of the runnel.
            // Stand inside the crown to measure the near shoot geometry.
            Self::CedarTip => {
                let h = site(33.10, -77.79, 0.)?;
                (
                    h + Vec3::new(-1.17, 8.83, 1.78),
                    h + Vec3::new(-0.78, 8.63, 1.475),
                )
            }
            Self::Thicket => (site(28., -56., 2.1)?, site(26., -92., 10.)?),
            Self::Canopy => (site(14., -37., 34.)?, site(57., -150., 15.)?),
            Self::Granite => (site(66., -132., 29.)?, site(82., -179., 2.)?),
            Self::Trail => (site(14.87, 16.09, 1.28)?, site(17.75, 12.8, 0.12)?),
            Self::Understory => (site(28., -63.5, 1.55)?, site(24.5, -73., 4.8)?),
            Self::Outlook => (site(122., -216., 25.)?, site(0., 4., 0.)?),
            Self::Path => {
                // Advance in metres, including on the curved part of the track.
                let track = |mut distance: f32, h: f32| -> Result<Vec3> {
                    for segment in lab::satoyama::TRAIL.windows(2) {
                        let [[x, z], [a, b]] = [segment[0], segment[1]];
                        let n = (a - x).hypot(b - z);
                        if distance <= n {
                            return site(x + (a - x) * distance / n, z + (b - z) * distance / n, h);
                        }
                        distance -= n;
                    }
                    Err("route extends beyond the footpath".into())
                };
                let d = 12.5 + 1.55 * phase as f32 / 60.;
                let p = track(d, 1.57 + 0.022 * (d * 8.1).sin())?;
                (p, track(d + 5.9, 0.7)?)
            }
            Self::Walk => {
                let from = site(x + 4.5 * u, z - 30. * u, 1.74)?;
                (from, from + Vec3::new(-2.4 + 3.8 * u, 0.48, -20.))
            }
            Self::Approach => {
                let from = site(x + 1.2 * u, z - 5. * u, 1.74)?;
                (from, from + Vec3::new(-2.8 * u, 0.54, -20.))
            }
            Self::Flight => (
                site(7. + 71. * u, -2. - 143. * u, 2.1 + u * 29.)?,
                site(57. + 51. * u, -150. - 44. * u, 12.)?,
            ),
            Self::Gallery => {
                return STATIONS[((tick - 1) / HOLD) as usize % STATIONS.len()].lens(ground, tick);
            }
            Self::StreamGallery => {
                return STREAM[((tick - 1) / HOLD) as usize % STREAM.len()].lens(ground, tick);
            }
            Self::StreamRun => lab::satoyama::valley::stream_run(tick),
            Self::MountainGallery => {
                return MOUNTAIN[((tick - 1) / HOLD) as usize % MOUNTAIN.len()].lens(ground, tick);
            }
            Self::Trailhead => (site(169., -17., 1.64)?, Vec3::new(174., 6.8, -31.)),
            Self::Footbridge => (site(179., -46., 1.64)?, Vec3::new(179., 5.58, -68.)),
            Self::Confluence => (Vec3::new(208., 22., -63.), Vec3::new(220., 6.4, -81.)),
            Self::Tributary => (site(219.5, -122., 2.)?, Vec3::new(214., 17., -132.)),
            // Clear the near oak crown and keep the talus and both turns in view.
            Self::Switchback => (Vec3::new(171.5, 37., -170.), Vec3::new(161., 25., -194.)),
            Self::GranitePass => (site(105., -235., 1.64)?, Vec3::new(130., 59., -215.)),
            Self::Lookout => {
                let [x, z] = lab::satoyama::valley::climb::LOOKOUT;
                (site(x, z, 1.64)?, Vec3::new(46., 4.5, 10.))
            }
            Self::Headwaters => (Vec3::new(290., 132., -29.), Vec3::new(260., 25., -182.)),
            Self::Cascade => (site(335.4, -161.6, 2.12)?, Vec3::new(338., 22.9, -174.)),
            Self::Gully => (site(44., -141., 9.2)?, Vec3::new(46., 19., -154.)),
            Self::ValleyGallery => {
                let i = ((tick - 1) / HOLD) as usize % (VALLEY.len() + 1);
                return VALLEY
                    .get(i)
                    .copied()
                    .unwrap_or(Self::Meadow)
                    .lens(ground, tick);
            }
            view => {
                let index = VALLEY
                    .iter()
                    .position(|&v| v == view)
                    .ok_or("unknown valley camera")?;
                let c = &lab::satoyama::valley::views(&ground.scene)
                    .ok_or("missing valley camera")?[index];
                (Vec3::from(c.eye), Vec3::from(c.target))
            }
        };
        Ok(Lens::look(p.to_array(), q.to_array()).with_surround(ground))
    }
}
