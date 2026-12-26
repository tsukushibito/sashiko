//! A deterministic, headless trip through three regions using two residency slots.
//! Pass a scratch save directory. Running twice should award the bridge pickup only once.
//! Append --recorded-walk to replay the original four walking intervals exactly.
use sashiko::{
    animation::{
        ClipTimeline, Marker,
        character::{
            Action, ActionClip, ActionSet, Character, Gaits, LegIk, Locomotion, Notification, Slot,
        },
    },
    math::{Pose3, Vec3},
    physics::{
        Bodies, BodyId, BodyKind, CapsuleMotor, PhysicsCapacity, PhysicsConfig, PhysicsError,
        PhysicsWorld,
    },
    save::{SaveData, SaveSlot},
    space::{NavMesh, OrbitCamera, WalkTriangle},
    streaming::{RegionId, Regions, Request},
};
use sashiko_renderer_pbr::{
    passes::temporal::{SurfacePoint, TemporalJitter},
    view::ViewId,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    error::Error,
    num::NonZeroU32,
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread::{self, Thread},
};

const SIDE: f32 = 8.;
#[cfg(feature = "memory-profiling")]
use sashiko_renderer_pbr::core::measurement::{CountingAllocator, Snapshot};
#[cfg(feature = "memory-profiling")]
#[global_allocator]
static HEAP: CountingAllocator<std::alloc::System> = CountingAllocator::new(std::alloc::System);
const HOME: RegionId = RegionId { x: 0, z: 0 };
const BRIDGE: RegionId = RegionId { x: 1, z: 0 };
const RUINS: RegionId = RegionId { x: 2, z: 0 };
const PICKUP: &str = "bridge-key";
const FACES: [[u32; 3]; 2] = [[0, 1, 2], [2, 1, 3]];
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default, Serialize, Deserialize)]
struct Progress {
    taken: BTreeSet<(RegionId, String)>,
}
impl SaveData for Progress {
    const VERSION: u32 = 1;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Terrain {
    heights: [f32; 2],
    pickup: Option<String>,
    wall_x: Option<f32>,
}

impl Terrain {
    fn read(id: RegionId) -> Result<Self> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/open_world")
            .join(format!("{}.json", id.x));
        let data: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        if !data.heights.iter().all(|h| h.is_finite())
            || data.wall_x.is_some_and(|x| !(0.0..=SIDE).contains(&x))
        {
            return Err("bad region data".into());
        }
        Ok(data)
    }
    fn points(&self, id: RegionId) -> [Vec3; 4] {
        let offset = |x, y, z| id.relative_to(HOME, Vec3::new(x, y, z), SIDE);
        let [left, right] = self.heights;
        [
            offset(0., left, 3.),
            offset(0., left, 5.),
            offset(SIDE, right, 3.),
            offset(SIDE, right, 5.),
        ]
    }
}

// One bounded I/O worker. A completed request carries the identity issued
// before the read, even if the player has already turned back.
struct Loader {
    sender: Option<SyncSender<Request>>,
    reader: Thread,
    ready: Receiver<(Request, std::result::Result<Terrain, String>)>,
}
impl Loader {
    fn start() -> (Self, thread::JoinHandle<()>) {
        let (send, inbox) = sync_channel::<Request>(1);
        let (outbox, ready) = sync_channel(1);
        let worker = thread::spawn(move || {
            // A first blocking recv can allocate after publishing the first
            // reply, inside the next walking interval. Sleep on the worker's
            // own token instead. Recheck the channel on every wake.
            loop {
                let ticket = match inbox.try_recv() {
                    Ok(ticket) => ticket,
                    Err(TryRecvError::Empty) => {
                        thread::park();
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                };
                let data = Terrain::read(ticket.region()).map_err(|e| e.to_string());
                if outbox.send((ticket, data)).is_err() {
                    break;
                }
            }
        });
        let reader = worker.thread().clone();
        (
            Self {
                sender: Some(send),
                reader,
                ready,
            },
            worker,
        )
    }

    fn request(&self, ticket: Request) -> Result<()> {
        self.sender.as_ref().ok_or("loader closed")?.send(ticket)?;
        // An unpark before park leaves a token, so a request cannot be
        // missed between the empty check and sleeping.
        self.reader.unpark();
        Ok(())
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        // Close before waking, including on early return from a crossing.
        drop(self.sender.take());
        self.reader.unpark();
    }
}

struct Resident {
    floor: BodyId,
    points: [Vec3; 4],
    pickup: Option<String>,
    wall: Option<BodyId>,
}

// Stitch the two prepared strips at a shared edge. The route sees the same
// height samples as collision. Building adjacency is a load-time operation.
fn navigation(a: (RegionId, [Vec3; 4]), b: (RegionId, [Vec3; 4])) -> Result<NavMesh> {
    let [(west, l), (east, r)] = if a.0.x < b.0.x { [a, b] } else { [b, a] };
    if l[2..] != r[..2] {
        return Err("region heights disagree".into());
    }
    let vertices = [l[0], l[1], l[2], l[3], r[2], r[3]];
    let faces = [west, east]
        .into_iter()
        .enumerate()
        .flat_map(|(n, region)| {
            FACES.map(|face| WalkTriangle {
                region,
                vertices: face.map(|index| index + 2 * n as u32),
            })
        })
        .collect::<Vec<_>>();
    Ok(NavMesh::new(&vertices, &faces)?)
}

struct Trip {
    regions: Regions<Resident>,
    progress: Progress,
    world: PhysicsWorld,
    motor: CapsuleMotor,
    player: Character,
    feet: Vec3,
    leg: LegIk,
    camera: OrbitCamera,
    last: Option<SurfacePoint>,
    markers: u32,
    #[cfg(feature = "memory-profiling")]
    motor_cost: Snapshot,
}

impl Trip {
    fn new(progress: Progress) -> Result<Self> {
        let rate = NonZeroU32::new(60).unwrap();
        let walk = ClipTimeline::new(1, rate, true, vec![], vec![[0.; 3], [0.0625, 0., 0.]])?;
        let gaits = Gaits::from_timelines(walk, None, 3.75, 5., rate)?;
        let dodge = ClipTimeline::new(
            4,
            rate,
            false,
            vec![Marker { frame: 2, id: 7 }],
            (0..=4).map(|i| [0.5 * i as f64, 0., 0.]).collect(),
        )?;
        let actions = ActionSet::new(vec![Action {
            id: 1,
            slot: Slot::Full,
            clip: ActionClip::Timeline(dodge),
            priority: 1,
            interrupt: None,
            fade_ticks: 0,
        }])?;
        Ok(Self {
            regions: Regions::new(2),
            progress,
            world: PhysicsWorld::prepare(PhysicsConfig {
                gravity: Vec3::ZERO,
                // Two resident floors, each with an optional wall.
                capacity: PhysicsCapacity::queries(4),
                ..Default::default()
            })?,
            motor: CapsuleMotor::new(0.3, 1.8, 0.25, 0.8, 0.2)?,
            player: Character::new(Locomotion::new(gaits), actions),
            feet: Vec3::new(4., 0.52, 4.),
            leg: LegIk::new(0.5, 0.5)?,
            camera: OrbitCamera::new(3., 0.15)?,
            last: None,
            markers: 0,
            #[cfg(feature = "memory-profiling")]
            motor_cost: Snapshot::default(),
        })
    }

    fn publish(&mut self, ticket: Request, terrain: Terrain) -> Result<()> {
        let id = ticket.region();
        let points = terrain.points(id);
        let tick = self.player.tick();
        self.regions
            .publish(ticket, tick, || {
                let (floor, _) = self
                    .world
                    .add_static_mesh(Pose3::IDENTITY, &points, &FACES)?;
                let wall = terrain
                    .wall_x
                    .map(|x| {
                        self.world
                            .add_box(
                                Pose3::from_translation(id.relative_to(
                                    HOME,
                                    Vec3::new(x, 1., 4.),
                                    SIDE,
                                )),
                                Vec3::new(0.1, 2., 1.),
                                BodyKind::Fixed,
                            )
                            .map(|(body, _)| body)
                    })
                    .transpose()?;
                self.world.synchronize();
                let pickup = terrain
                    .pickup
                    .filter(|name| !self.progress.taken.contains(&(id, name.clone())));
                Ok::<_, PhysicsError>(Resident {
                    floor,
                    points,
                    wall,
                    pickup,
                })
            })
            .map_err(|e| format!("activation failed: {e:?}"))?;
        println!("tick {tick}  region {} active", id.x);
        Ok(())
    }

    fn tick(&mut self, direction: f32, requests: &[u32]) -> Result<()> {
        let mut out = [Notification::MovementMarker(0); 4];
        let step = self
            .player
            .advance(self.player.tick() + 1, 3.75, requests, &mut out)?;
        for event in &out[..step.notifications] {
            if matches!(event, Notification::ActionMarker(_, 7)) {
                self.markers += 1;
            }
        }
        let movement = Vec3::X * (direction * step.motion.translation[0] as f32) - Vec3::Y * 0.025;
        #[cfg(feature = "memory-profiling")]
        let start = Snapshot::now();
        let actual = self
            .motor
            .resolve(&self.world, self.feet, movement, Bodies::Fixed);
        #[cfg(feature = "memory-profiling")]
        self.motor_cost.accumulate(Snapshot::now().since(start));
        self.feet += actual.translation;
        let floor = actual.ground.ok_or_else(|| {
            format!(
                "lost floor at tick {} near {:?}",
                self.player.tick(),
                self.feet
            )
        })?;
        let pose = self
            .leg
            .solve(
                self.feet + Vec3::Y * 0.9,
                floor.point + Vec3::Y * 0.05,
                Vec3::X,
            )
            .ok_or("no foot pose")?;
        let view = self
            .camera
            .follow(&self.world, self.feet + Vec3::Y * 1.25, 0., 0.2, 0.25)?;
        let camera = view.view(ViewId(0), [1280, 720], 60., [0.05, 100.])?;
        let point = SurfacePoint {
            view: TemporalJitter::new(camera.extent, camera.extent, self.player.tick())?
                .project(camera.camera)?,
            position: pose.ankle.to_array(),
        };
        let motion = point.motion(self.last, camera.extent);
        assert!(motion[3] > 0.);
        self.last = Some(point);
        Ok(())
    }

    fn crossing(
        &mut self,
        loader: &Loader,
        current: Request,
        destination: RegionId,
        recorded: Option<usize>,
    ) -> Result<Request> {
        let direction = (destination.x - current.region().x) as f32;
        let request = self
            .regions
            .request(destination)
            .map_err(|e| format!("{e:?}"))?;
        loader.request(request)?;
        // Advance on the current floor. This deterministic demo has an explicit
        // load boundary 16 ticks after requesting, before approaching the seam.
        for _ in 0..16 {
            self.tick(direction, &[])?;
        }
        let (ticket, result) = loader.ready.recv()?;
        let data = result.inspect_err(|_| {
            self.regions.cancel(ticket);
        })?;
        let points = data.points(destination);
        let old = self
            .regions
            .active(current.region())
            .ok_or("missing floor")?
            .0;
        let mut nav = navigation((current.region(), old.points), (destination, points))?;
        self.publish(ticket, data)?;
        let target = (points[0] + points[3]) * 0.5;
        #[cfg(feature = "memory-profiling")]
        let mut elapsed = [std::time::Duration::ZERO; 160];
        #[cfg(feature = "memory-profiling")]
        let before = (Snapshot::now(), self.player.tick(), self.motor_cost);
        nav.route(self.feet, target, 0.15, |id| {
            self.regions.active(id).is_some()
        })
        .map_err(|e| format!("route failed: {e:?}"))?;
        for _ in 0..recorded.unwrap_or(160) {
            if recorded.is_none() && (self.feet.x() - target.x()) * direction >= -0.04 {
                break;
            }
            #[cfg(feature = "memory-profiling")]
            let begin = std::time::Instant::now();
            self.tick(direction, &[])?;
            #[cfg(feature = "memory-profiling")]
            {
                elapsed[(self.player.tick() - before.1 - 1) as usize] = begin.elapsed();
            }
        }
        // The original return leg had three blocked strides on a flat
        // bridge. Replaying those inputs carries the capsule 0.19 m farther.
        let tolerance = if recorded.is_some() { 0.20 } else { 0.12 };
        assert!((self.feet - target).length() < tolerance);
        #[cfg(feature = "memory-profiling")]
        {
            let cost = Snapshot::now().since(before.0);
            let motor = self.motor_cost.since(before.2);
            let n = (self.player.tick() - before.1) as usize;
            let times = &mut elapsed[..n];
            times.sort_unstable();
            println!(
                "route plus {} ticks: Rust {:?}, motor {:?}, native {:?}, overflow {}",
                self.player.tick() - before.1,
                cost.rust.map(|event| event.calls),
                motor.rust.map(|event| event.calls),
                cost.native,
                cost.overflowed || motor.overflowed
            );
            if !times.is_empty() {
                println!(
                    "walk median {:?}, p95 {:?}, feet {:?}",
                    times[n / 2],
                    times[(95 * n).div_ceil(100) - 1],
                    self.feet
                );
            }
            assert!(cost.is_allocation_free() && motor.is_allocation_free());
        }
        let old = self.regions.retire(current).ok_or("retired twice")?;
        self.world.remove_body(old.floor)?;
        if let Some(wall) = old.wall {
            self.world.remove_body(wall)?;
        }
        self.world.synchronize();
        Ok(request)
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let directory = args.next().ok_or("pass a scratch save directory")?;
    let recorded = match args.next() {
        None => false,
        Some(arg) if arg == "--recorded-walk" && args.next().is_none() => true,
        _ => return Err("expected a save directory and optional --recorded-walk".into()),
    };
    let save = SaveSlot::new(directory);
    let mut trip = Trip::new(save.read()?)?;
    let (loader, worker) = Loader::start();
    let mut current = trip.regions.request(HOME).unwrap();
    trip.publish(current, Terrain::read(HOME)?)?;
    let mut awarded = 0;
    for (destination, ticks) in [(BRIDGE, 116), (RUINS, 110), (BRIDGE, 129), (HOME, 110)] {
        current = trip.crossing(&loader, current, destination, recorded.then_some(ticks))?;
        if let Some(name) = trip.regions.active_mut(current).unwrap().pickup.take() {
            assert!(trip.progress.taken.insert((destination, name)));
            awarded += 1;
        }
        if destination == RUINS {
            for i in 0..4 {
                trip.tick(1., if i == 0 { &[1] } else { &[] })?;
            }
            assert!((20.4..20.61).contains(&trip.feet.x()));
            assert_eq!(trip.markers, 1);
        }
    }
    drop(loader);
    worker.join().map_err(|_| "region worker failed")?;
    let key = (BRIDGE, PICKUP.to_owned());
    assert!(trip.progress.taken.contains(&key));
    save.update::<Progress>(|p| p.taken.extend(trip.progress.taken))?;
    assert!(save.read::<Progress>()?.taken.contains(&key));
    println!(
        "returned home, new keys {awarded}, dodge markers {}",
        trip.markers
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn loader_can_wake_after_a_failed_read_and_stop_between_requests() {
        let (loader, worker) = Loader::start();
        let mut regions = Regions::<()>::new(1);
        let missing = RegionId { x: -1, z: 0 };
        for region in [missing, HOME, BRIDGE, HOME] {
            let ticket = regions.request(region).unwrap();
            loader.request(ticket).unwrap();
            let (returned, terrain) = loader.ready.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(returned, ticket);
            assert_eq!(terrain.is_ok(), region != missing);
            assert!(regions.cancel(ticket));
        }
        drop(loader);
        worker.join().unwrap();
    }
}
