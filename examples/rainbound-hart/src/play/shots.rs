//! The story gallery skips uneventful frames. The trek presents every tick,
//! even when saving only one picture per second.
use super::*;
use crate::game::SWING;
use sashiko_renderer_pbr::WindowCapture;
use std::{
    fs::File,
    io::{BufWriter, Write},
    num::NonZeroU32,
};

const VIEWS: u32 = 20;

/// Uncaptured automated playback advances once per successful presentation.
/// Match Terrain Lab's millisecond array and keep all I/O outside the run.
pub(super) struct Intervals {
    file: File,
    ms: Vec<f64>,
}

impl Intervals {
    pub fn new(path: PathBuf) -> Result<Self> {
        Ok(Self {
            file: File::create_new(path)?,
            ms: Vec::with_capacity(pilot::TICK_LIMIT as usize),
        })
    }

    pub fn record(&mut self, interval: Duration) {
        self.ms.push(interval.as_secs_f64() * 1000.);
    }

    pub fn finish(self, ticks: u64) -> Result<()> {
        Self::write_ms(BufWriter::new(self.file), &self.ms, ticks)
    }

    fn write_ms(mut out: impl Write, intervals: &[f64], ticks: u64) -> Result<()> {
        if intervals.len() as u64 != ticks {
            return Err("expected one presentation interval per tick".into());
        }
        write!(out, "[")?;
        for (i, ms) in intervals.iter().enumerate() {
            if i > 0 {
                write!(out, ",")?;
            }
            write!(out, "{ms}")?;
        }
        writeln!(out, "]")?;
        out.flush()?;
        Ok(())
    }
}

pub(super) struct Gallery {
    dir: PathBuf,
    taken: u32,
    log: Option<(Sequence, BufWriter<File>)>,
}

struct Sequence {
    every: u64,
    saved: u64,
    presented: u64,
}

impl Sequence {
    fn new(every: NonZeroU32) -> Self {
        Self {
            every: u64::from(every.get()),
            saved: 0,
            presented: 0,
        }
    }

    fn due(&self, tick: u64, last: bool) -> bool {
        last || (tick - 1).is_multiple_of(self.every)
    }

    fn record(&mut self, tick: u64, captured: bool) -> Result<()> {
        if tick != self.presented + 1 {
            return Err(format!("non-sequential presentation at tick {tick}").into());
        }
        self.presented = tick;
        self.saved += u64::from(captured);
        Ok(())
    }

    fn complete(&self, end: u64) -> bool {
        // Include the last view once, even if it falls between samples.
        end > 0 && self.presented == end && self.saved == 1 + (end - 1).div_ceil(self.every)
    }
}

impl Gallery {
    pub fn new(dir: PathBuf, every: Option<NonZeroU32>) -> Result<Self> {
        std::fs::create_dir(&dir)?;
        let log = if let Some(every) = every {
            let mut w = BufWriter::new(File::create_new(dir.join("route.csv"))?);
            writeln!(
                w,
                "tick,leg,chapter,metres,x,y,z,eye_x,eye_y,eye_z,yaw,pitch,occluded,trees0,trees1,trees2,trees3,trees4,trees5,tree_changes,rocks,rock_changes,dropped,stance_error_m,rock0,rock1,rock2,rock3,resident_trees,hart_x,hart_y,hart_z,hart_motion"
            )?;
            Some((Sequence::new(every), w))
        } else {
            None
        };
        Ok(Self { dir, taken: 0, log })
    }

    pub fn batch(&self, g: &Game) -> u128 {
        if self.log.is_some() || g.ticks < 24 || g.chapter == Chapter::Rain {
            1
        } else if g.target().is_some() {
            3
        } else {
            12
        }
    }

    pub fn take(&mut self, g: &Game) -> Option<PathBuf> {
        use Chapter::*;
        let elapsed = g.elapsed;
        let pose = g.target().map(|e| e.motion);
        let i = match g.chapter {
            Fields if g.ticks >= 23 && g.ticks < 100 => 0,
            Fields if g.hunter.draw >= 27 => 1,
            Hounds if elapsed > 700 && elapsed < 1_000 => 2,
            Hounds if (SWING - 8..=SWING - 4).contains(&g.hunter.slash) => 4,
            Hounds
                if g.target()
                    .is_some_and(|e| e.feet.distance_squared(g.hunter.feet) < 125.) =>
            {
                3
            }
            Mud if g.hunter.draw >= 23 => 5,
            Crossing if g.hunter.feet.x() > 56. => 6,
            Warrior if elapsed > 47 && elapsed < 185 => 7,
            Warrior
                if pose == Some(Motion::Approach)
                    && g.target()
                        .is_some_and(|e| e.feet.distance_squared(g.hunter.feet) < 144.) =>
            {
                8
            }
            Warrior if pose == Some(Motion::Windup) => 9,
            Chase if elapsed > 133 && elapsed < 356 => 10,
            Hart if pose == Some(Motion::Windup) && g.cleansed == 0 => 11,
            Hart if pose == Some(Motion::Charge) && g.hunter.dodge > 0 => 12,
            Hart if pose == Some(Motion::Recover) && g.hunter.draw > 30 => {
                13 + usize::from(g.cleansed)
            }
            Rain if elapsed < 20 => 16,
            Rain if elapsed == 66 => 17,
            Rain if (135..144).contains(&elapsed) => 18,
            Rain if pilot::finished(g) => 19,
            _ => return None,
        };
        if self.taken & (1 << i) != 0 {
            return None;
        }
        self.taken |= 1 << i;
        Some(
            self.dir
                .join(format!("{i:02}-{:?}-{:05}.png", g.chapter, g.ticks)),
        )
    }

    pub fn travel(&self, g: &Game, t: &Trek) -> Option<PathBuf> {
        let (sequence, _) = self.log.as_ref()?;
        sequence
            .due(g.ticks, t.finished(g))
            .then(|| self.dir.join(format!("{:05}-{:?}.png", g.ticks, t.leg)))
    }

    // The residency and level counts belong to the just-presented frame.
    pub fn presented(
        &mut self,
        g: &Game,
        t: &Trek,
        world: &TerrainRenderer,
        captured: bool,
    ) -> Result<()> {
        let Some((sequence, out)) = self.log.as_mut() else {
            return Ok(());
        };
        sequence.record(g.ticks, captured)?;
        let [x, y, z] = g.hunter.feet.to_array();
        let [a, b, c] = g.view.eye.to_array();
        let trees = world.woodland.counts;
        let [l0, l1, l2, l3, l4, l5] = trees.levels;
        let rocks = &world.rocks.counts;
        let [r0, r1, r2, r3] = rocks.camera;
        write!(
            out,
            "{},{:?},{:?},{:.3},{x},{y},{z},{a},{b},{c},{},{},{},{l0},{l1},{l2},{l3},{l4},{l5},{},{},{},{},{},{r0},{r1},{r2},{r3},{}",
            g.ticks,
            t.leg,
            g.chapter,
            t.walked,
            g.view.yaw,
            g.view.pitch,
            t.occluded,
            trees.transitions,
            rocks.instances,
            rocks.transitions,
            rocks.dropped,
            t.boot_error,
            trees.resident
        )?;
        // The stag can leave the frame and wait below the pass. Its
        // position survives pursuit, combat and the end of the hunt.
        if let Some(hart) = g
            .foes
            .first()
            .filter(|e| e.kind == crate::combat::Kind::Hart)
        {
            let [x, y, z] = hart.feet.to_array();
            writeln!(out, ",{x},{y},{z},{:?}", hart.motion)?;
        } else {
            writeln!(out, ",,,,")?;
        }
        if rocks.dropped > 0 {
            return Err(format!("missing rock instances at tick {}", g.ticks).into());
        }
        Ok(())
    }

    pub fn complete(mut self, g: &Game) -> Result<()> {
        if let Some((sequence, mut out)) = self.log.take() {
            out.flush()?;
            if !sequence.complete(g.ticks) {
                return Err("missing trek view".into());
            }
            println!("Saved {} trek views", sequence.saved);
            return Ok(());
        }
        println!(
            "Saved {} views, mask {:#x}",
            self.taken.count_ones(),
            self.taken
        );
        if !pilot::finished(g) || self.taken != (1 << VIEWS) - 1 {
            return Err("incomplete route or missing shot".into());
        }
        Ok(())
    }
}

pub(super) fn record(renderer: &mut WindowRenderer, tick: u64, path: &Path) -> Result<()> {
    if !renderer.wait_idle(Duration::from_secs(60))? {
        return Err("capture timeout".into());
    }
    let capture = renderer.take_capture()?.ok_or("missing capture")?;
    if capture.tag != tick {
        return Err("unexpected capture tick".into());
    }
    save(path, capture)
}

fn save(path: &Path, capture: WindowCapture<'_>) -> Result<()> {
    let srgb = std::array::from_fn::<_, 256, _>(|i| {
        let x = i as f32 / 255.;
        let y = if x <= 0.0031308 {
            x * 12.92
        } else {
            1.055 * x.powf(1. / 2.4) - 0.055
        };
        (255. * y).round() as u8
    });
    let [w, h] = capture.extent;
    let out = std::io::BufWriter::new(std::fs::File::create_new(path)?);
    let mut encoder = png::Encoder::new(out, w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fastest);
    let pixels: Vec<_> = capture
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| p[..3].iter().map(|v| srgb[*v as usize]))
        .collect();
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rehearsal::CLEAR;

    #[test]
    fn presentation_intervals_keep_order_and_reject_incomplete_runs() {
        let mut out = Vec::new();
        let ms = [16.5, 32., 15.75];
        assert!(Intervals::write_ms(&mut out, &ms, 4).is_err());
        assert!(out.is_empty());
        Intervals::write_ms(&mut out, &ms, 3).unwrap();
        assert_eq!(out, b"[16.5,32,15.75]\n");
    }

    #[test]
    fn the_trek_keeps_both_endpoints_and_rejects_gaps() {
        for (every, end, count) in [(1, 7, 7), (60, 1, 1), (60, 61, 2), (60, 62, 3)] {
            let mut s = Sequence::new(NonZeroU32::new(every).unwrap());
            for tick in 1..=end {
                let due = s.due(tick, tick == end);
                if tick == 1 || tick == end {
                    assert!(due);
                }
                s.record(tick, due).unwrap();
            }
            assert_eq!(s.saved, count);
            assert!(s.complete(end));
            assert!(s.record(end, true).is_err());
            assert!(s.record(end + 2, false).is_err());
            s.record(end + 1, false).unwrap();
            if (end - 1).is_multiple_of(u64::from(every)) {
                assert!(!s.complete(end + 1));
            }
        }
    }

    #[test]
    fn the_capture_schedule_includes_every_encounter_and_the_rain() {
        let mut g = Game::new(&CLEAR).unwrap();
        let mut gallery = Gallery {
            dir: PathBuf::new(),
            taken: 0,
            log: None,
        };
        while !pilot::finished(&g) {
            for _ in 0..gallery.batch(&g) {
                g.step(&CLEAR, pilot::input(&g)).unwrap();
                pilot::validate(&g).unwrap();
            }
            gallery.take(&g);
        }
        gallery.complete(&g).unwrap();
    }
}
