//! Repeatable benchmark only. The game never allocates the full test population.
use sashiko::asset::Digest;
use sashiko::vegetation::{cooked::tree::PrototypeId, tree::SugiStand};

pub const ARCHIVE: &str = "forest-trial.sfr";
pub const TREES: [PrototypeId; 4] = [
    PrototypeId::cedar(SugiStand::Margin, 0),
    PrototypeId::cedar(SugiStand::Closed, 1),
    PrototypeId::cedar(SugiStand::Closed, 2),
    PrototypeId::cedar(SugiStand::Dense, 0),
];

pub fn revision() -> Digest {
    Digest::of(b"forest-trial-1")
}

pub fn height(x: f32, z: f32) -> f32 {
    25. * (x * 0.006 + z * 0.004).sin() + 16. * (z * 0.011).cos() + 0.00006 * x * x
}

#[cfg(feature = "review-cli")]
fn instances() -> Vec<sashiko::asset::forest::Instance> {
    use sashiko::asset::forest::Instance;
    let mut state = 83375731u32;
    let mut rnd = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as f32 / 16777216.
    };
    let mut instances = Vec::with_capacity(320 * 320);
    for row in 0..320 {
        for col in 0..320 {
            let x = -1000. + (col as f32 + 0.2 + 0.6 * rnd()) * 6.25;
            let z = -1000. + (row as f32 + 0.2 + 0.6 * rnd()) * 6.25;
            let id = row * 320 + col;
            let authored = id % 127 == 0;
            let prototype = if authored {
                super::world::forest::SCAN
            } else {
                TREES[(rnd() * 4.) as usize].index()
            };
            instances.push(Instance {
                id,
                authored,
                prototype: prototype as u32,
                root: [x, height(x, z), z],
                scale: [2.6 + 0.8 * rnd(); 3],
                yaw: rnd() * std::f32::consts::TAU,
                members: 1,
            });
        }
    }
    instances
}

#[cfg(feature = "review-cli")]
pub fn prepare(folder: &std::path::Path) -> std::io::Result<()> {
    use sashiko::asset::forest::Domain;
    let trees = instances();
    let prototypes = super::world::forest::prototypes(folder)?;
    let cook = Domain {
        origin: [-1000.; 2],
        side: 2000.,
    }
    .cook(revision(), &prototypes, &trees, None)?;
    sashiko_world_review_core::storage::atomic(&folder.join(ARCHIVE), &cook.bytes)?;
    eprintln!(
        "{} trees, {} pages, {} bytes",
        trees.len(),
        cook.rebuilt,
        cook.bytes.len()
    );
    Ok(())
}

#[cfg(all(test, feature = "review-cli"))]
#[test]
fn each_square_hectare_contains_256_trees() {
    let mut cells = [0; 400];
    for tree in instances() {
        let [x, _, z] = tree.root;
        let index = |x: f32| ((x + 1000.) / 100.) as usize;
        cells[index(z) * 20 + index(x)] += 1;
    }
    assert_eq!(cells, [256; 400]);
}

#[cfg(feature = "capture")]
pub fn camera(frame: u64) -> sashiko::space::OrbitView {
    use sashiko::math::Vec3;
    // One loop flies 1.6 km in each direction, with a camera cut
    // at the far end and the same route back through evicted cells.
    let t = (frame % 960) as f32;
    let sign = if t < 480. { 1. } else { -1. };
    let z = 800. - (t - 480.).abs() * (1600. / 480.);
    let x = 160. * (z * 0.003).sin();
    let eye = Vec3::new(x, height(x, z) + 42., z);
    let forward = Vec3::new(0.48 * (z * 0.003).cos() * sign, -0.27, sign).normalize_or_zero();
    sashiko::space::OrbitView { eye, forward }
}

#[cfg(feature = "capture")]
#[derive(Clone, Copy)]
pub struct Trial {
    pub height: u32,
    pub faults: bool,
}

#[cfg(feature = "capture")]
impl Trial {
    pub fn open(
        self,
        folder: &std::path::Path,
        fov: f32,
    ) -> std::io::Result<sashiko::vegetation::forest::Forest> {
        use sashiko::vegetation::forest::{Archive, Forest, View};
        use std::io::{self, Read, Seek};
        let file = std::fs::File::open(folder.join(ARCHIVE))?;
        if !self.faults {
            let pose = camera(0);
            let view = View::new(pose.eye, pose.forward, self.height, fov.to_radians());
            return Forest::prepare_at(
                Archive::read(file, revision())?,
                Default::default(),
                Some(view),
            );
        }
        // Issue real I/O through the same archive and worker. The index and
        // mandatory root load synchronously. Delay and fail the first
        // optional page, then stall periodically during cancellation.
        struct Faults {
            file: std::fs::File,
            pages: u32,
            owner: std::thread::ThreadId,
        }
        impl Seek for Faults {
            fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
                self.file.seek(pos)
            }
        }
        impl Read for Faults {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if std::thread::current().id() != self.owner {
                    self.pages += 1;
                    if self.pages == 1 {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    if self.pages.is_multiple_of(37) {
                        std::thread::sleep(std::time::Duration::from_millis(35));
                    }
                }
                self.file.read(buf)
            }
        }
        Forest::prepare(Archive::read(
            Faults {
                file,
                pages: 0,
                owner: std::thread::current().id(),
            },
            revision(),
        )?)
    }
}
