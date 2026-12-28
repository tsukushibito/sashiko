//! Replay normal inputs. --shots samples the route sparsely between encounters.
use super::*;
use crate::game::SWING;
use sashiko_renderer_pbr::WindowCapture;

const VIEWS: u32 = 20;

pub(super) struct Gallery {
    dir: PathBuf,
    taken: u32,
}

impl Gallery {
    pub fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir(&dir)?;
        Ok(Self { dir, taken: 0 })
    }

    pub fn batch(&self, g: &Game) -> u128 {
        if g.ticks < 24 || g.chapter == Chapter::Rain {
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

    pub fn complete(&self, g: &Game) -> Result<()> {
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
    fn the_capture_schedule_includes_every_encounter_and_the_rain() {
        let mut g = Game::new(&CLEAR).unwrap();
        let mut gallery = Gallery {
            dir: PathBuf::new(),
            taken: 0,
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
