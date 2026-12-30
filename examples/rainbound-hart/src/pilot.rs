//! Deterministic controller. Uses the same movement, camera, aiming, damage
//! windows and collisions as a human. Never edits an actor or a story flag.
use super::{
    Game, Result,
    combat::{DRAW_TIME, HART_CURSES, Kind, Motion},
    game::Action,
    trail::{Chapter, Ground, flat},
};
use sashiko::App;

pub fn input(game: &Game) -> Action {
    let hero = &game.hunter;
    let p = hero.feet;
    let mut action = Action::default();
    if game.chapter == Chapter::Rain {
        if finished(game) {
            // The headless check continues through free play back to the village.
            action.movement = [0., 1.];
            action.focus = true;
            action.sprint = true;
        } else if game.elapsed < 120 {
            action.focus = true;
            action.movement = [0., -1.];
        }
        return action;
    }
    if let Some(foe) = game.target() {
        let range = flat(foe.feet - p).length();
        if range < 14. || foe.motion != Motion::Idle {
            action.focus = true;
            let threat = foe.motion == Motion::Charge && range < 5.;
            if threat && hero.dodge == 0 {
                action.evade = true;
                action.movement = [
                    if game.cleansed.is_multiple_of(2) {
                        1.
                    } else {
                        -1.
                    },
                    0.,
                ];
            } else if foe.kind == Kind::Hound && game.foes.iter().all(|e| e.hp > 0) {
                if range > 1.55 {
                    action.movement = [0., 1.];
                } else {
                    action.slash = true;
                }
            } else if foe.kind == Kind::Hart {
                action.draw = foe.motion == Motion::Recover && hero.draw < DRAW_TIME;
            } else if foe.kind == Kind::Warrior {
                action.draw = hero.draw < DRAW_TIME
                    || !matches!(foe.motion, Motion::Windup | Motion::Recover);
            } else if range < 2. && foe.kind != Kind::Straw {
                action.slash = true;
            } else {
                action.draw = hero.draw < DRAW_TIME;
            }
            return action;
        }
    }
    // Follow tracks with the same F + W + Shift available on a keyboard.
    action.movement = [0., 1.];
    action.focus = true;
    action.sprint = true;
    action
}

pub fn finished(game: &Game) -> bool {
    game.chapter == Chapter::Rain && game.elapsed >= 360
}

pub const TICK_LIMIT: u64 = 36_000;

pub fn validate(game: &Game) -> Result<()> {
    if game.hunter.hp == 0 || game.ticks >= TICK_LIMIT {
        return Err(format!(
            "route interrupted at {:?} tick {} hp {} feet {:?}, guide {:?}, enemies {:?}",
            game.chapter,
            game.ticks,
            game.hunter.hp,
            game.hunter.feet,
            game.guide(),
            game.foes
        )
        .into());
    }
    if finished(game) && (game.kills != 4 || game.cleansed != HART_CURSES) {
        return Err("incomplete encounters".into());
    }
    Ok(())
}

pub fn check(
    mut app: App<Game>,
    ground: &impl Ground,
    mut trek: Option<crate::trek::Trek>,
) -> Result<()> {
    // These are process counters. Only the standalone route owns the heap
    // exclusively. A parallel test harness is not a measurement boundary.
    #[cfg(all(feature = "memory-profiling", not(test)))]
    let mut updates = sashiko_heap::HeapSnapshot::default();
    let mut dodges = 0;
    let mut swings = 0;
    let mut shots = 0;
    let initial = app.game.hunter.feet;
    let mut ending = 0;
    while ending == 0 || app.game.hunter.feet.distance_squared(initial) > 2.25 {
        let chapter = app.game.chapter;
        let previous = app.game.hunter.dodge;
        let old = app.game.hunter.feet;
        let eye = app.game.view.eye;
        #[cfg(all(feature = "memory-profiling", not(test)))]
        let start = sashiko_heap::HeapSnapshot::now();
        app.try_advance(
            1,
            |_, g| trek.as_mut().map_or_else(|| input(g), |t| t.input(g)),
            |g, a| g.step(ground, a),
        )?;
        if let Some(t) = &mut trek {
            t.observe(&app.game, old, eye, ground)?;
        }
        #[cfg(all(feature = "memory-profiling", not(test)))]
        updates.accumulate(sashiko_heap::HeapSnapshot::now().since(start));
        let g = &app.game;
        validate(g)?;
        if g.hunter.dodge > previous {
            dodges += 1;
        }
        swings += u32::from(g.hunter.slash == crate::game::SWING);
        shots += u32::from(g.hunter.release == crate::game::BOW_COOLDOWN);
        if ending == 0 && finished(g) {
            ending = g.ticks;
        }
        if (g.hunter.feet - old).length() > 0.45 {
            return Err(format!("unexpected step at tick {}", g.ticks).into());
        }
        if g.chapter != chapter {
            println!(
                "{:>6}   {:?} -> {:?}   {:?}   HP {}",
                g.ticks, chapter, g.chapter, g.hunter.feet, g.hunter.hp
            );
        }
    }
    let g = &app.game;
    if let Some(t) = trek {
        t.verify(g)?;
    }
    if dodges == 0 || swings == 0 || shots == 0 || g.ticks == ending {
        return Err("missing combat action or return to village".into());
    }
    #[cfg(all(feature = "memory-profiling", not(test)))]
    {
        println!(
            "fixed updates • rust {:?} • overflow {}",
            updates.events.map(|v| v.calls),
            updates.overflowed
        );
        if !updates.is_allocation_free() {
            return Err("unexpected allocation in fixed update".into());
        }
    }
    println!(
        "Complete • {ending} ticks to ending • {} foes defeated • {} curses lifted • {dodges} dodges • sword × {swings} • {shots} shots • home at {} ticks",
        g.kills, g.cleansed, g.ticks
    );
    Ok(())
}
