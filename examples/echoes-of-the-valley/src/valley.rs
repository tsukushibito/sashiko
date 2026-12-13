//! World-space metres. The dry river cuts across the eastern shrine.
use sashiko::{
    math::{Pose3, Vec3},
    physics::{BodyId, BodyKind, ColliderId, HeightGrid, PhysicsWorld},
    regions::{PublishError, RegionId, Regions, Request},
};
use std::sync::mpsc::{self, Receiver, SyncSender};

pub type Site = [f32; 2];
pub const CAMP: Site = [0., 194.];
pub const BLOOMS: [Site; 3] = [[-133., 70.], [-201., 39.], [-150., -27.]];
pub const BELLS: [Site; 3] = [[150., 34.], [160., 40.], [170., 34.]];
pub const MELODY: [usize; 5] = [1, 0, 2, 0, 1];
pub const ALTAR: Site = [160., -14.];
pub const ARENA: Site = [0., -173.];
pub const RELIC: Site = [0., -192.];
pub const PASS: Site = [40., -126.];
pub const RETURN: Site = [40., -70.];

pub fn dist(p: Vec3, [x, z]: Site) -> f32 {
    (p.x() - x).hypot(p.z() - z)
}
pub fn ground(x: f32, z: f32) -> f32 {
    let north = ((-z - 20.) * 0.16).clamp(0., 20.);
    let hills = (x * 0.041).sin() * (z * 0.035).cos() * 3.6 + (x * 0.09 + z * 0.04).cos() * 0.75;
    let edge = ((x.abs().max(z.abs()) - 212.) / 38.).clamp(0., 1.);
    let mass = north + hills + edge * edge * (20. + 6. * (x * 0.12 + z * 0.16).cos());
    let arena = ((x.hypot(z + 173.) - 30.) / 30.).clamp(0., 1.);
    let canyon = (((x - 160.).abs().max((z - 10.).abs()) - 36.) / 26.).clamp(0., 1.);
    let trench =
        ((20. - (x - 160.).abs()) / 4.).clamp(0., 1.) * ((8. - (z - 10.).abs()) / 2.).clamp(0., 1.);
    ((20. - mass) * (1. - arena) + mass) * canyon - trench * 7.
}
pub fn at([x, z]: Site) -> Vec3 {
    Vec3::new(x, ground(x, z), z)
}
pub fn id(p: Vec3) -> RegionId {
    let index = |v: f32| ((v + 250.) / 100.).floor() as i32;
    RegionId {
        x: index(p.x()),
        z: index(p.z()),
    }
}

pub fn grid(r: RegionId) -> HeightGrid {
    HeightGrid::sample(
        Vec3::new((r.x * 100 - 250) as f32, 0., (r.z * 100 - 250) as f32),
        50,
        2.,
        ground,
    )
    .unwrap()
}
pub fn platform(t: u64) -> Vec3 {
    let phase = (t % 720) as f32;
    Vec3::new(
        160.,
        -0.21,
        18. - 16. * ((phase.min(720. - phase) - 90.) / 180.).clamp(0., 1.),
    )
}

/// Leave the old roads, the canyon and the sanctuary floor clear.
fn on_road(p: Vec3, margin: f32) -> bool {
    let (x, z) = (p.x(), p.z());
    x.abs() < 6. + margin
        || (x - 40.).abs() < 9. + margin && z < 0.
        || dist(p, ARENA) < 36. + margin
        || dist(p, [160., 12.]) < 35. + margin
        || (x.abs() + z - 194.).abs() < 10. + margin
        || (z - 0.22 * x - 5.).abs() < 9. + margin
        || (z - 32. + x * 0.29).abs() < 9. + margin
        || (z + 132. + 0.7 * x).abs() < 9. + margin && x < 0.
        || (z + 38. - x * 0.15).abs() < 9. + margin && x > 0.
        || (x - 0.15 * (194. - z)).abs() < 6. + margin
        || x < -115. && z < 84. && z > -42.
}
#[derive(Clone, Copy)]
pub enum Prop {
    Tree,
    Boulder,
    Bush,
}
/// Deterministic placement shared by the visual LODs and streaming collision.
pub fn scenery(mut add: impl FnMut(Prop, Vec3, Vec3, f32)) {
    let mut seed = 6318u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    for i in 0..25 {
        let r = cell(i);
        for j in 0..30 {
            let p = at([
                (r.x - 2) as f32 * 100. + random() * 96. - 48.,
                (r.z - 2) as f32 * 100. + random() * 96. - 48.,
            ]);
            let yaw = random() * std::f32::consts::TAU;
            let scale = 1.2 + random() * 2.4;
            if p.x().abs() < 5.
                || dist(p, ARENA) < 32.
                || (p.x() - 40.).abs() < 9.
                || dist(p, [160., 12.]) < 34.
            {
                continue;
            }
            let kind = if j < 4 {
                Prop::Tree
            } else if j < 13 {
                Prop::Boulder
            } else {
                Prop::Bush
            };
            if matches!(kind, Prop::Bush) || !on_road(p, scale) {
                add(kind, p, Vec3::ONE * scale, yaw);
            }
        }
    }
    for s in [-1., 1.] {
        for k in 0..25 {
            let q = at([(27. + random() * 60.) * s, -157. + k as f32 * 13.2]) - Vec3::Y * 1.5;
            let size = Vec3::new(7. + random() * 10., 5. + random() * 16., 8.);
            if !on_road(q, size.x()) {
                add(Prop::Boulder, q, size, random() * 6.);
            }
        }
        for k in 0..20 {
            let q = at([s * (5. + random() * 10.), 190. - random() * 13.]);
            let kind = if k < 2 {
                Prop::Tree
            } else if k < 7 {
                Prop::Boulder
            } else {
                Prop::Bush
            };
            if matches!(kind, Prop::Bush) || (q.x().abs() + q.z() - 194.).abs() > 5. {
                add(kind, q, Vec3::ONE * (1. + random() * 2.2), random() * 6.);
            }
        }
    }
}

// Landmarks use the same boxes for their graphics, camera and collision.
pub fn monuments(mut add: impl FnMut(Vec3, Vec3)) {
    add(Vec3::new(0., 28., -210.), Vec3::new(39., 10., 10.));
    for x in [-16.0_f32, 16., -9., 9.] {
        for z in [-199., -183., -159.] {
            let h = if x.abs() > 12. { 14. } else { 10. };
            add(
                Vec3::new(x, 20. + h * 0.5, z),
                Vec3::new(1.35, h * 0.5, 1.35),
            );
            add(Vec3::new(x, 20. + h, z), Vec3::new(1.95, 0.65, 1.95));
        }
    }
    for z in [-199., -159.] {
        add(Vec3::new(0., 31., z), Vec3::new(12., 0.95, 1.7));
        add(Vec3::new(0., 32.2, z), Vec3::new(10., 0.38, 1.5));
    }
    for z in (-128..=-68).step_by(4) {
        let z = z as f32;
        for x in [34., 46.] {
            add(at([x, z]) + Vec3::Y, Vec3::new(1.5, 6., 2.));
        }
        add(at([40., z]) + Vec3::Y * 7., Vec3::new(8., 2., 2.2));
    }
    for [x, z] in [BLOOMS[0], BLOOMS[1], BLOOMS[2], ALTAR, [160., 40.]] {
        for s in [-1., 1.] {
            let base = at([x + s * 6., z - 4.]);
            add(base + Vec3::Y * 2., Vec3::new(0.9, 3., 0.9));
            add(base + Vec3::Y * 5., Vec3::new(1.25, 0.3, 1.25));
        }
    }
}
struct Tile {
    bodies: Vec<BodyId>,
}

/// All installs happen between simulation ticks. Stale replies cannot place bodies.
pub struct Valley {
    pub physics: PhysicsWorld,
    regions: Regions<Tile>,
    tickets: [Option<Request>; 25],
    tx: SyncSender<Request>,
    rx: Receiver<(Request, HeightGrid)>,
    pub lift: (BodyId, ColliderId),
    gate: Option<BodyId>,
    pub published: u64,
    center: Option<RegionId>,
}
fn ordinal(r: RegionId) -> usize {
    (r.z * 5 + r.x) as usize
}
pub fn cell(i: usize) -> RegionId {
    RegionId {
        x: (i % 5) as i32,
        z: (i / 5) as i32,
    }
}
impl Default for Valley {
    fn default() -> Self {
        Self::new()
    }
}
impl Valley {
    pub fn new() -> Self {
        let (tx, read) = mpsc::sync_channel::<Request>(12);
        let (send, rx) = mpsc::sync_channel(12);
        std::thread::spawn(move || {
            while let Ok(ticket) = read.recv() {
                if send.send((ticket, grid(ticket.region()))).is_err() {
                    break;
                }
            }
        });
        let mut physics = PhysicsWorld::new(Vec3::ZERO, 1. / 60.);
        let lift = physics.add_box(
            Pose3::from_translation(platform(0) - Vec3::Y * 25.),
            Vec3::new(3., 0.25, 2.5),
            BodyKind::Fixed,
        );
        let gate = physics
            .add_box(
                Pose3::from_translation(at(PASS) + Vec3::Y * 2.),
                Vec3::new(4.5, 3., 0.6),
                BodyKind::Fixed,
            )
            .0;
        physics.synchronize();
        Self {
            physics,
            regions: Regions::new(12),
            tickets: [None; 25],
            tx,
            rx,
            lift,
            gate: Some(gate),
            published: 0,
            center: None,
        }
    }
    pub fn active(&self, r: RegionId) -> bool {
        self.regions.active(r).is_some()
    }
    pub fn open_pass(&mut self) {
        if let Some(gate) = self.gate.take() {
            self.physics.remove_body(gate).unwrap();
            self.physics.synchronize();
        }
    }
    pub fn update(&mut self, p: Vec3, tick: u64) {
        let here = id(p);
        let mut dirty = false;
        if self.center != Some(here) {
            self.center = Some(here);
            let wanted = |r: RegionId| (r.x - here.x).abs() <= 1 && (r.z - here.z).abs() <= 1;
            for i in 0..25 {
                if !wanted(cell(i))
                    && let Some(old) = self.tickets[i].take()
                    && !self.regions.cancel(old)
                {
                    for body in self.regions.retire(old).unwrap().bodies {
                        self.physics.remove_body(body).unwrap();
                    }
                    dirty = true;
                }
            }
            for r in
                std::iter::once(here).chain((0..25).map(cell).filter(|&r| r != here && wanted(r)))
            {
                if self.tickets[ordinal(r)].is_none() {
                    let ticket = self.regions.request(r).unwrap();
                    if self.tx.try_send(ticket).is_ok() {
                        self.tickets[ordinal(r)] = Some(ticket);
                    } else {
                        self.regions.cancel(ticket);
                        self.center = None;
                        break;
                    }
                }
            }
        }
        // Bound work published per tick, even if several jobs finished together.
        if let Ok((ticket, terrain)) = self.rx.try_recv() {
            let result = self.regions.publish(ticket, tick, || {
                let mut bodies = vec![terrain.install(&mut self.physics)?.0];
                let mut collider = |center: Vec3, half: Vec3| {
                    if id(center) == ticket.region() {
                        bodies.push(
                            self.physics
                                .add_box(Pose3::from_translation(center), half, BodyKind::Fixed)
                                .0,
                        );
                    }
                };
                monuments(&mut collider);
                collider(at([-12., 194.]) + Vec3::Y, Vec3::new(1.85, 1.1, 2.7));
                scenery(|kind, p, s, yaw| match kind {
                    Prop::Tree => collider(
                        p + Vec3::Y * s.y(),
                        Vec3::new(0.11 * s.x(), s.y(), 0.11 * s.z()),
                    ),
                    Prop::Boulder => {
                        let (a, b) = yaw.sin_cos();
                        let radius = |x: f32, z: f32| (x * s.x() * 0.71).hypot(z * s.z() * 0.4);
                        collider(
                            p + Vec3::Y * (0.27 * s.y()),
                            Vec3::new(radius(b, a), 0.32 * s.y(), radius(a, b)),
                        );
                    }
                    Prop::Bush => (),
                });
                Ok::<_, &str>(Tile { bodies })
            });
            match result {
                Ok(()) => {
                    dirty = true;
                    self.published += 1;
                }
                Err(PublishError::Stale) => (),
                Err(PublishError::Prepare(e)) => panic!("invalid generated terrain {e}"),
            }
        }
        if dirty {
            self.physics.synchronize();
        }
    }
    pub fn ready(&self, p: Vec3) -> bool {
        [-1., 1.].into_iter().all(|x| {
            [-1., 1.]
                .into_iter()
                .all(|z| self.active(id(p + Vec3::new(x, 0., z))))
        })
    }
}
