//! Two pointed toes, two smaller dewclaws, a pressed rim and a shallow
//! meniscus. Clear water transmits the underlying wet soil or wood grain.
use super::*;
use crate::trail::{Mark, Trail, flat};
use sashiko::landscape::render::decals::{self, Pigment, relief_tile, value_noise};
use sashiko::terrain::{BlockFinish, GrassPaint, GrassStroke, GroundTrack, Meadow};
use sashiko_renderer_pbr::material::graph::decal::{Atlas, Projector};

const EARTH: u8 = 4;
mod crossing;

fn fade(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

// Positive inside the impression. V increases toward the next hoof.
// Each cleft has a fuller outer wall, tapering towards the leading tip.
fn imprint(x: f32, y: f32) -> f32 {
    let u = x.abs();
    let t = y - 0.09;
    let tip = 0.28 - 0.13 * t - 0.08 * t * t;
    let width = 0.235 - 0.12 * t;
    let toe = 1. - ((u - tip) / width).hypot(t / 0.64);
    let dew = 1. - ((u - 0.37) / 0.103).hypot((y + 0.69) / 0.12);
    toe.max(dew)
}

fn pool(x: f32, y: f32, variant: u8) -> Pigment {
    let deck = variant == EARTH;
    let key = 73.14 * f32::from(variant) + 8.4;
    let n = |f| value_noise(f * x + key, f * y - key);
    let (broad, grit, grain) = (n(3.1), n(23.), n(84.));
    let offset = x * (key * 0.39).sin() * 0.069;
    let d = imprint(x + 0.021 * broad, y + offset) + 0.092 * n(7.) + 0.064 * grit + 0.038 * grain;
    let wet = fade(15. * (d - 0.034));
    let line = fade(1. - (d - 0.11).abs() * 14.);
    // Wind and broken edges leave different disturbances in the two toes.
    let side = if variant.is_multiple_of(2) { 1. } else { -1. };
    let ring = (x - 0.26 * side + 0.055 * key.sin()).hypot(y - offset + 0.17 * key.cos());
    let ripple = (ring * 74.).sin() * fade(1. - ((ring - 0.2) * 6.).abs());
    let clarity = fade(2.15 * d + 0.21 * broad + 0.12 * grit - 0.14 * y);
    let soil = 0.77 + 0.35 * grit + 0.39 * grain + 0.18 * broad;
    // One achromatic factor attenuates the receiver's diffuse response.
    // The water has no pigment of its own. Light, the view and the surface
    // normal determine the reflection, including its colour.
    let bed = if deck { 0.43 } else { 0.51 };
    let transmission = bed * (0.51 + 0.49 * clarity);
    let rim = if deck { 0.56 } else { 0.26 + 0.22 * soil };
    let wall = fade(1. - (d + 0.14).abs() * 3.7);
    let collar = fade(2.05 * (d + 0.57 + 0.18 * grit + 0.17 * grain));
    let lip = if deck {
        // A film wets the grain without pressing a hollow into the planks.
        0.45 * wet
    } else {
        3.2 * wall * soil - 3.35 * fade(5.1 * (d + 0.025)) + (1. - wet) * grain
    };
    Pigment {
        rgb: [rim * (1. - wet) + transmission * wet; 3],
        coverage: fade((x.abs() - 0.024) * 30.)
            * wet.max(if deck { 0.38 * collar } else { 0.83 * collar }),
        relief: lip + wet * (0.64 * line + (0.09 + 0.061 * key.sin()) * ripple + 0.3 * broad),
        roughness: (0.74 + 0.15 * grain) * (1. - wet) + wet * (0.079 + 0.091 * (1. - clarity)),
    }
}

struct Tread {
    center: Vec3,
    spread: f32,
}

// Navigation follows straight chords between landmarks. At bends the
// actual worn surface can be half a metre to either side of that chord.
// Keep the same station along the route so marks don't bunch up at ends.
fn tread<'a>(mark: &Mark, lanes: impl Iterator<Item = &'a GroundTrack>) -> Tread {
    let p = flat(mark.feet);
    let side = mark.direction.cross(Vec3::Y);
    let mut best = 1.;
    let mut result = Tread {
        center: p,
        spread: 1.,
    };
    for lane in lanes {
        for pair in lane.path.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|[x, z]| Vec3::new(x, 0., z));
            let v = b - a;
            let length2 = v.dot(v);
            // Don't follow a crossing trail or extend a road along a bridge.
            if length2 == 0. || mark.direction.dot(v).powi(2) < 0.5 * length2 {
                continue;
            }
            let delta = a + v * ((p - a).dot(v) / length2).clamp(0., 1.) - p;
            let distance = delta.dot(delta) / lane.radius.powi(2);
            if distance < best {
                best = distance;
                result.center = p + side * delta.dot(side);
                result.spread = (lane.radius / 0.7).min(1.);
            }
        }
    }
    result
}

// Preserve the grass species and the outer tips of each tuft. Short sections
// bound brush queries to the neighbourhood of the trail at preparation time.
fn trample(meadow: &mut Meadow, marks: &[Tread]) {
    for start in (0..marks.len().saturating_sub(1)).step_by(10) {
        let last = (start + 10).min(marks.len() - 1);
        let path = marks[start..=last]
            .iter()
            .map(|m| [m.center.x(), m.center.z()])
            .collect();
        meadow.strokes.push(GrassStroke {
            path,
            radius: 1.08,
            paint: GrassPaint::Stature(Some(6)),
        });
    }
    // Short grass retains its lateral reach. Keep the pressure line on a
    // narrow footpath free of roots, leaving the feathered verge intact.
    for stretch in marks.chunk_by(|a, b| (a.spread < 1.) == (b.spread < 1.)) {
        if stretch[0].spread < 1. {
            meadow.strokes.push(GrassStroke {
                path: stretch
                    .iter()
                    .map(|s| [s.center.x(), s.center.z()])
                    .collect(),
                radius: 0.415,
                paint: GrassPaint::Exclude(true),
            });
        }
    }
}

pub(super) fn prepare(ground: &mut TerrainRuntime, trail: &Trail) -> Result<Atlas> {
    let steps: Vec<_> = trail
        .marks
        .iter()
        .map(|m| tread(m, ground.scene.tracks.values()))
        .collect();
    if let Some(meadow) = &mut ground.scene.meadow {
        trample(meadow, &steps);
    }
    let mut set = decals::Set::landscape(ground)?;
    let tile = u8::try_from(set.tiles.len())?;
    for variant in 0..=EARTH {
        set.tiles.push(relief_tile(|x, y| pool(x, y, variant)));
    }
    let crossing = crossing::Passage::from(trail);
    crossing.soak(&mut set, &ground.scene.blocks)?;
    // Opposite directions have distinct IDs. At the bridge use the deck's
    // collision height, including the lateral offset of the footprint.
    let first_id = set.marks.len();
    for direction in [1., -1.] {
        for (i, (mark, step)) in trail.marks.iter().zip(&steps).enumerate() {
            let ahead = mark.direction * direction;
            let right = ahead.cross(Vec3::Y);
            let side = if i % 2 == 0 { 1. } else { -1. };
            let phase = i as f32 * 2.399963;
            let center = step.center + right * (side * step.spread * (0.116 + 0.026 * phase.sin()));
            let p = [center.x(), center.z()];
            let feet = ground.feet(p)?;
            let bed = ground.detail.height(p).ok_or("hoof outside terrain")?;
            let deck = ground.scene.blocks.iter().any(|b| {
                matches!(b.finish, BlockFinish::CrossPlank(_)) && crossing.supports(b, feet)
            });
            let raised = deck || feet.y() > bed + 0.07;
            let scale = 1. + 0.066 * (phase * 1.47).cos();
            set.marks.push(Projector {
                center: feet.to_array(),
                right: (right + ahead * (0.085 * side + 0.062 * phase.sin())).to_array(),
                size: [0.47 * scale, 0.51 * scale],
                half_depth: if raised { 0.068 } else { 0.19 },
                receivers: if deck {
                    decals::STRUCTURES
                } else if raised {
                    decals::STRUCTURES | decals::ROCK
                } else {
                    decals::SOIL | decals::ROCK | decals::STRUCTURES
                },
                sequence: if deck && direction < 0. {
                    crossing.order(feet)
                } else {
                    u16::try_from(set.marks.len() - first_id + 1)?
                },
                tile: tile
                    + if raised {
                        EARTH
                    } else {
                        (23. * (1. + phase.sin())) as u8 % EARTH
                    },
                relief: if raised { 0.24 } else { 0.03 },
                stain: 1.,
                // Normal-incidence water reflectance for IOR 1.333.
                f0: 0.0204,
                ..Default::default()
            });
        }
    }
    set.pack()?.ok_or_else(|| "missing hoofprints".into())
}

fn window(near: f32, goal: usize, count: usize, returning: bool) -> [f32; 2] {
    let goal = goal as f32;
    let count = count as f32;
    if returning {
        [
            count + 1. + goal.max(near - 14.),
            count + 1. + (near + 2.).min(count - 1.),
        ]
    } else {
        [1. + (near - 2.).max(0.), 1. + goal.min(near + 14.)]
    }
}

fn following(game: &Game) -> [f32; 2] {
    let goal = game.trail.goal(game.chapter);
    let returning = game.near > goal
        || (game.near == goal && matches!(game.chapter, Chapter::Chase | Chapter::Hart));
    // Advance the two boundary opacities smoothly between successive prints.
    let marks = &game.trail.marks;
    let here = marks[game.near].feet;
    let offset = game.hunter.feet - here;
    let step = |j: usize| {
        let v = marks[j].feet - here;
        (offset.dot(v) / v.dot(v).max(1e-6)).clamp(0., 0.5)
    };
    let near = game.near as f32 + step((game.near + 1).min(marks.len() - 1))
        - step(game.near.saturating_sub(1));
    window(near, goal, marks.len(), returning)
}

#[derive(Default)]
pub(super) struct Reveal {
    interval: [f32; 2],
    deck: [f32; 2],
}

impl Reveal {
    fn sample(&mut self, game: &Game) -> ([f32; 2], f32) {
        // Freeze the last prints while the valley fills with rain. Walking
        // back towards the village cannot spawn a new trail in this chapter.
        if game.chapter != Chapter::Rain {
            self.interval = following(game);
        }
        (self.interval, 1. - spread(game))
    }

    pub(super) fn update(&mut self, world: &mut TerrainRenderer, game: &Game) -> Result<()> {
        let (range, opacity) = self.sample(game);
        world.decal_sequence(decals::SOIL | decals::ROCK, range, opacity)?;
        if game.chapter != Chapter::Rain {
            self.deck = if matches!(game.chapter, Chapter::Chase | Chapter::Hart) {
                crossing::Passage::from(&game.trail).passed(game.foes[0].feet)
            } else {
                range
            };
        }
        world.decal_sequence(decals::STRUCTURES, self.deck, opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rehearsal::CLEAR;
    #[test]
    fn toes_are_split_and_water_is_smoother_than_the_compressed_rim() {
        for v in 0..=EARTH {
            assert_eq!(pool(0., 0.18, v).coverage, 0.);
            let water = pool(0.27, 0.09, v);
            assert_eq!(water.coverage, 1.);
            assert!(water.roughness < pool(0.56, 0.09, v).roughness);
            assert_eq!(pool(-0.37, -0.69, v).coverage, 1.);
            assert_eq!(pool(0.98, 0.91, v).coverage, 0.);
            assert_eq!(water.relief < 0., v != EARTH);
        }
    }
    #[test]
    fn water_has_no_colour_and_carries_the_receiver_through_every_texel() {
        for v in 0..=EARTH {
            for texel in relief_tile(|x, y| pool(x, y, v)) {
                let [r, g, b, a] = texel.color;
                assert_eq!([r, g, b], [r; 3]);
                if a != 0 {
                    assert!(r > 0);
                }
                assert_eq!(texel.surface[3], 0);
            }
        }
    }

    #[test]
    fn reverse_ids_do_not_overlap_the_outward_trail() {
        assert_eq!(window(0., 50, 100, false), [1., 15.]);
        assert_eq!(window(4.5, 50, 100, false), [3.5, 19.5]);
        assert_eq!(window(49., 50, 100, false), [48., 51.]);
        assert_eq!(window(99., 50, 100, true), [186., 200.]);
        assert_eq!(window(0., 0, 100, true), [101., 103.]);
    }

    #[test]
    fn bends_follow_the_worn_strip_without_following_a_crossing_or_clustering_at_a_bridge() {
        let mark = Mark {
            feet: Vec3::new(0.36, 3., 1.),
            direction: Vec3::new(0., 0., 1.),
        };
        let path = GroundTrack {
            path: vec![[0., 0.], [0., 2.]],
            radius: 0.46,
            cart: false,
        };
        let crossing = GroundTrack {
            path: vec![[0., 1.], [2., 1.]],
            ..path
        };
        let print = tread(&mark, [&crossing, &path].into_iter());
        assert_eq!(print.center, Vec3::new(0., 0., 1.));
        assert!(print.spread < 1.);
        let road = GroundTrack {
            radius: 1.67,
            ..path
        };
        let deck = Mark {
            feet: Vec3::new(0.98, 1., 2.7),
            ..mark
        };
        let print = tread(&deck, std::iter::once(&road));
        assert_eq!(print.center.z(), deck.feet.z());
        assert!(print.center.x().abs() < 1e-5);
        assert_eq!(print.spread, 1.);
        let off = Mark {
            feet: Vec3::new(2., 0., 1.),
            ..mark
        };
        assert_eq!(tread(&off, std::iter::once(&road)).center, off.feet);
    }

    #[test]
    fn a_turn_keeps_both_halves_of_the_trail_low_and_the_shoulders_intact() {
        let trail = Trail::read(&CLEAR).unwrap();
        let mut meadow = Meadow {
            seed: 1,
            patch_size_m: None,
            stands: Default::default(),
            strokes: Vec::new(),
        };
        let marks: Vec<_> = trail
            .marks
            .iter()
            .map(|m| tread(m, std::iter::empty()))
            .collect();
        trample(&mut meadow, &marks);
        for m in &trail.marks {
            let cut = meadow.at([m.feet.x(), m.feet.z()]);
            assert_eq!(cut.stature, Some(6));
            assert!(!cut.excluded && cut.density.is_none());
        }
        let p = trail.start() - trail.marks[0].direction * 1.2;
        assert_eq!(meadow.at([p.x(), p.z()]).stature, None);

        meadow.strokes.clear();
        let sample = |z, spread| Tread {
            center: Vec3::new(0., 0., z),
            spread,
        };
        trample(
            &mut meadow,
            &[
                sample(0., 1.),
                sample(2., 0.65),
                sample(4., 0.65),
                sample(6., 1.),
            ],
        );
        assert!(meadow.at([0.41, 3.]).excluded);
        for point in [[0., 0.], [0.42, 3.], [0., 6.]] {
            let edge = meadow.at(point);
            assert!(!edge.excluded && edge.stature.is_some());
        }
    }

    #[test]
    fn the_last_track_fades_in_place_even_if_the_player_heads_home() {
        let mut game = Game::new(&CLEAR).unwrap();
        let mut prints = Reveal::default();
        game.chapter = Chapter::Hart;
        game.near = game.trail.goal(game.chapter) + 3;
        game.hunter.feet = game.trail.marks[game.near].feet;
        let (range, full) = prints.sample(&game);
        assert!(range[0] > game.trail.marks.len() as f32 && full == 1.);
        game.chapter = Chapter::Rain;
        game.near = 0;
        game.hunter.feet = game.trail.start();
        game.elapsed = 65;
        assert_eq!(prints.sample(&game), (range, 0.5));
        game.elapsed = 131;
        assert_eq!(prints.sample(&game), (range, 0.));
    }
}
