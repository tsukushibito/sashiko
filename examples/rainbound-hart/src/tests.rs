use super::*;
use combat::{Arrow, Enemy, HART_CURSES, Hit, Kind, Motion};
use game::{Action, HEARTS};
use rehearsal::{CLEAR, Floor};
use sashiko::math::Vec3;
use trail::Chapter;

#[test]
fn playable_from_the_hamlet_to_the_rain_with_regular_controls() {
    pilot::check(App::new(Game::new(&CLEAR).unwrap(), RATE), &CLEAR, None).unwrap();
}

#[test]
fn survey_follows_the_published_detour_then_finishes_the_same_hunt() {
    let g = Game::new(&CLEAR).unwrap();
    let p = g.trail.destination(Chapter::Warrior);
    let start = [p.x(), p.z()];
    let path = [
        start,
        [start[0] + 2., start[1] - 8.],
        [start[0] - 2., start[1] - 12.],
    ];
    assert!(trek::Trek::new(&g, &CLEAR, &path[..1]).is_err());
    assert!(trek::Trek::new(&g, &CLEAR, &path[1..]).is_err());
    let trek = trek::Trek::new(&g, &CLEAR, &path).unwrap();
    pilot::check(App::new(g, RATE), &CLEAR, Some(trek)).unwrap();
}

#[test]
fn retry_restarts_only_the_current_encounter_even_after_cleansing() {
    let mut g = Game::new(&CLEAR).unwrap();
    let mut retried = None;
    while !pilot::finished(&g) {
        if retried != Some(g.chapter)
            && match g.chapter {
                Chapter::Hart => g.cleansed == 1,
                Chapter::Rain => false,
                _ => g.elapsed > 100,
            }
        {
            let (chapter, kills) = (g.chapter, g.kills);
            g.step(
                &CLEAR,
                Action {
                    retry: true,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!((g.chapter, g.kills, g.elapsed), (chapter, kills, 0));
            assert!(g.cleansed == 0 && g.arrows.is_empty());
            if chapter == Chapter::Hart {
                assert_eq!(g.foes[0].hp, HART_CURSES);
            }
            retried = Some(chapter);
        }
        g.step(&CLEAR, pilot::input(&g)).unwrap();
        pilot::validate(&g).unwrap();
    }
    assert_eq!(retried, Some(Chapter::Hart));
}

#[test]
fn tracks_stay_underfoot_after_a_long_shot_and_turn_back_after_an_overshoot() {
    let mut game = Game::new(&CLEAR).unwrap();
    game.foes[0].hp = 0;
    game.step(&CLEAR, Action::default()).unwrap();
    assert_eq!(game.chapter, Chapter::Hounds);
    assert_eq!(game.near, 0);
    assert!((game.guide() - game.hunter.feet).length() < 7.);
    let deck = game.trail.goal(Chapter::Crossing);
    let near = game.trail.nearest(game.trail.marks[deck + 1].feet);
    assert_eq!(
        game.trail.guide(Chapter::Crossing, near, 4),
        game.trail.marks[deck].feet
    );
}

#[test]
fn second_hound_waits_until_the_hunter_comes_into_range() {
    let mut dog = Enemy::new(Kind::Hound, Vec3::ZERO, 0.);
    dog.time = 100;
    for _ in 0..240 {
        dog.update(&CLEAR, Vec3::Z * 40.);
    }
    assert_eq!(dog.time, 100);
    for _ in 0..100 {
        dog.update(&CLEAR, Vec3::Z * 10.);
    }
    assert_eq!(dog.motion, Motion::Approach);
}

#[test]
fn manual_orbit_recovers_from_a_wall_without_delaying_the_look_input() {
    let mut g = Game::new(&CLEAR).unwrap();
    let arm = |g: &Game| (g.view.eye - (g.hunter.feet + Vec3::Y * game::EYE_HEIGHT)).length();
    let full = arm(&g);
    let wall = Floor { wall: true };
    g.step(&wall, Action::default()).unwrap();
    let short = arm(&g);
    // The wall stops the probe a fifth of the way along the arm.
    assert!((short - (full * 0.2 - 0.04)).abs() < 0.0001);
    let yaw = g.view.yaw;
    let turn = Action {
        look: [0.21, 0.],
        ..Default::default()
    };
    g.step(&CLEAR, turn).unwrap();
    assert!((g.view.yaw - yaw - 0.21).abs() < 1e-5);
    assert!((arm(&g) - short - 0.075).abs() < 0.0001);
    for _ in 0..50 {
        let previous = arm(&g);
        g.step(&CLEAR, Action::default()).unwrap();
        assert!((arm(&g) - (previous + 0.075).min(full)).abs() < 0.0001);
    }
    assert!((arm(&g) - full).abs() < 0.0001);
    g.step(&wall, Action::default()).unwrap();
    g.step(
        &CLEAR,
        Action {
            retry: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!((arm(&g) - full).abs() < 0.0001);
}

#[test]
fn looking_up_at_a_curse_keeps_the_camera_above_the_grass() {
    let mut g = Game::new(&CLEAR).unwrap();
    let mut hart = Enemy::new(
        Kind::Hart,
        g.hunter.feet - Vec3::Z * 4.,
        std::f32::consts::PI,
    );
    hart.motion = Motion::Recover;
    hart.time = 160;
    g.foes[0] = hart;
    g.chapter = Chapter::Hart;
    for _ in 0..50 {
        g.step(
            &CLEAR,
            Action {
                draw: true,
                focus: true,
                ..Default::default()
            },
        )
        .unwrap();
    }
    let sight = (hart.target() - g.view.eye).normalize_or_zero();
    assert!(g.view.eye.y() >= game::EYE_HEIGHT);
    assert!(sight.dot(g.view.axes()[2]) > 0.9999);
}

#[test]
fn the_same_stag_runs_over_the_bridge_and_turns_in_the_meadow() {
    let mut game = Game::new(&CLEAR).unwrap();
    let mut crossed = false;
    for _ in 0..10_000 {
        let previous = game
            .foes
            .first()
            .filter(|e| e.motion == Motion::Flee)
            .copied();
        game.step(&CLEAR, pilot::input(&game)).unwrap();
        if let Some(old) = previous {
            let stag = game.foes[0];
            assert!((stag.feet - old.feet).length() < 0.12);
            if game.chapter == Chapter::Hart {
                crossed = true;
                if stag.motion != Motion::Flee {
                    assert!((stag.feet - game.trail.destination(Chapter::Hart)).length() < 0.12);
                    return;
                }
            }
        }
    }
    panic!("stag did not arrive in meadow, crossed={crossed}");
}

#[test]
fn a_held_draw_releases_once_and_never_fires_during_a_pause_in_input() {
    let mut game = Game::new(&CLEAR).unwrap();
    for _ in 0..190 {
        game.step(
            &CLEAR,
            Action {
                draw: true,
                ..Default::default()
            },
        )
        .unwrap();
    }
    assert!(game.arrows.is_empty());
    for _ in 0..10 {
        game.step(&CLEAR, Action::default()).unwrap();
    }
    assert_eq!(game.arrows.len(), 1);
    assert_eq!(game.arrows[0].power, 2);
    assert_eq!(game.arrows[0].age, 10);
}

#[test]
fn bridge_requires_the_deck_not_the_riverbed() {
    let mut g = Game::new(&CLEAR).unwrap();
    g.chapter = Chapter::Crossing;
    g.foes.clear();
    let deck = g.trail.destination(g.chapter);
    g.hunter.feet = deck - Vec3::Y;
    g.step(&CLEAR, Action::default()).unwrap();
    assert_eq!(g.chapter, Chapter::Crossing);
    g.hunter.feet = deck;
    g.step(&CLEAR, Action::default()).unwrap();
    assert_eq!(g.chapter, Chapter::Warrior);
}

fn shot(foe: &mut Enemy, aim: Vec3, ground: &Floor) -> Option<Hit> {
    let mut arrow = Arrow::fire(aim + Vec3::Z, aim, 42, true);
    arrow.fly(ground, std::slice::from_mut(foe))
}

#[test]
fn arrow_stops_at_the_first_obstacle_even_on_a_fast_segment() {
    let mut foe = Enemy::new(Kind::Hound, Vec3::ZERO, 0.);
    let p = foe.body();
    assert_eq!(shot(&mut foe, p, &Floor { wall: true }), None);
    assert_eq!(foe.hp, 2);
    assert_eq!(shot(&mut foe, p, &CLEAR), Some(Hit::Wound));
    assert_eq!(foe.hp, 0);
}

#[test]
fn guard_is_open_only_while_raising_or_recovering_the_sword() {
    let mut foe = Enemy::new(Kind::Warrior, Vec3::ZERO, 0.);
    let body = foe.body();
    assert_eq!(shot(&mut foe, body, &CLEAR), Some(Hit::Guard));
    assert_eq!(foe.hp, 5);
    foe.motion = Motion::Windup;
    assert_eq!(shot(&mut foe, body, &CLEAR), Some(Hit::Wound));
    assert_eq!(foe.hp, 3);
}

#[test]
fn body_hits_and_closed_antlers_never_count_as_purification() {
    let mut hart = Enemy::new(Kind::Hart, Vec3::ZERO, std::f32::consts::PI);
    hart.motion = Motion::Charge;
    let knot = hart.curse(HART_CURSES);
    assert_eq!(shot(&mut hart, knot, &CLEAR), Some(Hit::Sealed));
    for remaining in (1..=HART_CURSES).rev() {
        hart.motion = Motion::Recover;
        let body = hart.body();
        assert_eq!(shot(&mut hart, body, &CLEAR), Some(Hit::Body));
        assert_eq!(hart.hp, remaining);
        let aim = hart.target();
        assert_eq!(shot(&mut hart, aim, &CLEAR), Some(Hit::Cleanse));
        assert_eq!(hart.hp, remaining - 1);
        assert_ne!(hart.motion, Motion::Recover);
    }
    assert_eq!(hart.motion, Motion::Peace);
}

#[test]
fn loss_stops_input_until_retry_and_retry_does_not_skip_a_fight() {
    let mut g = Game::new(&CLEAR).unwrap();
    g.foes[0].hp = 0;
    g.step(&CLEAR, Action::default()).unwrap();
    let start = g.hunter.feet;
    g.hunter.hp = 0;
    g.step(
        &CLEAR,
        Action {
            movement: [1., 1.],
            ..Action::default()
        },
    )
    .unwrap();
    assert_eq!(g.hunter.feet, start);
    g.step(
        &CLEAR,
        Action {
            retry: true,
            ..Action::default()
        },
    )
    .unwrap();
    assert_eq!(
        (g.hunter.hp, g.chapter, g.foes.len()),
        (HEARTS, Chapter::Hounds, 2)
    );
}

#[test]
fn dodging_prevents_damage_and_cancels_a_draw() {
    let mut g = Game::new(&CLEAR).unwrap();
    g.chapter = Chapter::Hounds;
    let mut enemy = Enemy::new(Kind::Hound, g.hunter.feet + Vec3::Z, 0.);
    enemy.motion = Motion::Charge;
    enemy.time = 3;
    g.foes[0] = enemy;
    g.hunter.draw = 42;
    g.step(
        &CLEAR,
        Action {
            evade: true,
            ..Action::default()
        },
    )
    .unwrap();
    assert_eq!(g.hunter.hp, HEARTS);
    assert!(g.arrows.is_empty());
    assert_eq!(g.hunter.draw, 0);
}
