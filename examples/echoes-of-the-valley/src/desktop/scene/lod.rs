//! Screen error, distance fade and the complementary draws for one rock.
use super::*;
use sashiko_renderer::model::{LodBlend, ScreenLod};

pub(super) fn fade(distance: f32, limit: f32) -> u8 {
    (((limit - distance) / (limit * 0.14).max(1.)).clamp(0., 1.) * 255.).round() as u8
}

#[derive(Clone, Copy)]
pub(super) struct RockLod {
    coarse: Piece,
    error: f32,
    state: ScreenLod,
}
impl RockLod {
    pub(super) fn new(coarse: Piece, error: f32) -> Self {
        Self {
            coarse,
            error,
            state: ScreenLod::default(),
        }
    }
}

fn sway(o: &mut RenderObject, pos: Vec3, clock: u64) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut key = DefaultHasher::new();
    (pos.to_array().map(f32::to_bits), o.mesh).hash(&mut key);
    o.motion = Some(temporal::MotionId {
        instance: key.finish(),
        generation: 1,
    });
    let t = 0.037 * clock as f32 + pos.x() * 0.53 + pos.z() * 0.3;
    let p = o.transform.transform_point([0.; 3]);
    let axis =
        |a: Vec3| Vec3::from_array(o.transform.transform_point(a.to_array())) - Vec3::from_array(p);
    let y = axis(Vec3::Y);
    o.transform = basis(
        p.into(),
        axis(Vec3::X),
        y + Vec3::X * y.length() * (t.sin() * 0.07),
        axis(Vec3::Z),
    );
}

pub(super) struct LodView<'a> {
    pub(super) game: &'a Game,
    pub(super) focus: Vec3,
    pub(super) scale: f32,
    focal: f32,
    #[cfg(feature = "review")]
    pub(super) review: bool,
    tolerance: f32,
}

impl<'a> LodView<'a> {
    pub(super) fn new(game: &'a Game, focus: Vec3, height: u32, high: bool) -> Self {
        Self {
            game,
            focus,
            scale: if high { 1.45 } else { 1. },
            #[cfg(feature = "review")]
            review: false,
            focal: height as f32 * 0.5 / (super::super::VERTICAL_FOV * 0.5).to_radians().tan(),
            tolerance: if high { 1.4 } else { 2. },
        }
    }

    #[cfg(feature = "review")]
    pub(super) fn for_review(mut self, height: u32, review: Option<&super::Review>) -> Self {
        if let Some(settings) = review {
            self.focal = height as f32 * 0.5 / (settings.fov_y * 0.5).to_radians().tan();
            self.review = true;
        }
        self
    }

    pub(super) fn append(&self, item: &mut Placement, visible: &mut Vec<RenderObject>) {
        // Keep a single hysteresis decision for both meshes, including while
        // the placement is temporarily outside the distance limit.
        let rock = item.rock.as_mut().map(|rock| {
            // A saved viewpoint must not depend on the approach direction.
            #[cfg(feature = "review")]
            if self.review {
                rock.state = ScreenLod::default();
            }
            let depth = (item.pos - self.game.view.eye).dot(self.game.view.forward);
            let blend = rock
                .state
                .select(rock.error, self.focal, depth, self.tolerance);
            (rock.coarse, blend)
        });
        let distance = (item.pos - self.focus).length();
        let far = item.far * self.scale;
        if distance < item.near * self.scale || distance > far {
            return;
        }
        let mut object = item.o;
        if item.sway {
            if !self.game.world.active(id(item.pos)) {
                return;
            }
            sway(&mut object, item.pos, self.game.clock);
        }
        if let Some((coarse, LodBlend { fine, fine_shadow })) = rock {
            if fine != 0 {
                let mut detail = object;
                detail.transform = detail.transform.with_lod_coverage(fine, false);
                detail.casts_shadow &= fine_shadow;
                visible.push(detail);
                if fine != 255 {
                    let mut proxy = coarse.object(object.transform.with_lod_coverage(fine, true));
                    proxy.casts_shadow = object.casts_shadow && !fine_shadow;
                    visible.push(proxy);
                }
                return;
            }
            object = coarse.object(object.transform);
            object.casts_shadow &= !fine_shadow;
        }
        let coverage = fade(distance, far);
        if coverage > 0 {
            object.transform = object.transform.with_lod_coverage(coverage, false);
            visible.push(object);
        }
    }
}
