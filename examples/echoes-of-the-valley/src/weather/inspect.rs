//! Optional headless diagnostics. No file access or formatting during play.
use crate::Game;
use sashiko::{
    environment::{DAY, SECOND, Snapshot},
    math::Vec3,
};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, BufWriter, Write},
};

pub(crate) fn observation(plan: super::Playback, snapshot: Snapshot, p: Vec3) -> Value {
    let s = snapshot.sample(p);
    let w = s.weather;
    json!({
        "plan":plan,"time":snapshot.time, "position_m":p,
        "to_sun":snapshot.sun.direction, "solar_elevation_deg":snapshot.sun.elevation_rad.to_degrees(),
        "daylight_lux":super::direct_lux(&snapshot),
        "direct_lux":super::sky().at(&snapshot).direct_lux,"sky_lux":super::sky().at(&snapshot).sky_lux,
        "velocity_mps":s.velocity, "temperature_c":w.temperature_c,"humidity":w.humidity,
        "pressure_pa":w.pressure_pa,"cloud_cover":w.cloud_cover,"cloud_base_m":w.cloud_base_m,
        "cloud_depth_m":w.cloud_depth_m,"cloud_offset_m":snapshot.cloud_offset_m,
        "rain_mm_h":w.rain_mm_h,"extinction_per_m":w.extinction_per_m,
        "visibility_m":w.visibility_m(),"moisture":w.moisture
    })
}

pub(crate) fn diagnostics(
    game: &Game,
    args: &[OsString],
) -> Result<bool, Box<dyn std::error::Error>> {
    let arg = |key: &str| args.iter().position(|v| v == key);
    let mut done = false;
    if let Some(i) = arg("--probe-weather") {
        let coord = |j| -> Result<f32, Box<dyn std::error::Error>> {
            let x = args
                .get(j)
                .and_then(|v: &OsString| v.to_str())
                .ok_or("expected --probe-weather X Y Z")?
                .parse::<f32>()?;
            if !x.is_finite() {
                return Err("invalid weather coordinate".into());
            }
            Ok(x)
        };
        let p = Vec3::new(coord(i + 1)?, coord(i + 2)?, coord(i + 3)?);
        println!(
            "{}",
            observation(game.weather.playback(), game.environment(), p)
        );
        done = true;
    }
    if let Some(i) = arg("--weather-map") {
        let path = args.get(i + 1).ok_or("expected --weather-map FILE.svg")?;
        let mut file = BufWriter::new(File::create_new(path)?);
        map(&mut file, game.environment(), game.weather.playback().seed)?;
        file.flush()?;
        done = true;
    }
    Ok(done)
}

// Both panels sample the same 500 m square at y=2 m. X right, Z down.
fn map(out: &mut impl Write, sky: Snapshot, seed: u32) -> io::Result<()> {
    let t = sky.time.solar % DAY / SECOND;
    writeln!(
        out,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1120 688" width="1120" height="688" font-family="system-ui,sans-serif" fill="#edf7f7">
<defs><marker id="tip" viewBox="0 0 6 6" markerWidth="4" markerHeight="4" refX="5" refY="3" orient="auto"><path d="M0 0L6 3L0 6Z"/></marker></defs>
<rect width="1120" height="688" fill="#101c28"/>
<text x="40" y="44" font-size="23" font-weight="bold">残響の谷　{:02}:{:02}:{:02}</text>
<text x="1080" y="44" text-anchor="end">Seed {seed}　｜　Y = 2 m　｜　1 区画 = 100 m</text>"##,
        t / 3600,
        t / 60 % 60,
        t % 60
    )?;
    for (side, label) in ["雲量　0 – 100%", "降水強度　0 – 15 mm/h"]
        .iter()
        .enumerate()
    {
        writeln!(
            out,
            r#"<g transform="translate({} 104)"><text y="-16" font-size="18">{label}</text>"#,
            40 + side * 540
        )?;
        for j in 0..50 {
            for i in 0..50 {
                let p = Vec3::new((10 * i - 245) as f32, 2., (10 * j - 245) as f32);
                let w = sky.sample(p).weather;
                let (level, target) = if side == 0 {
                    (w.cloud_cover, [186., 198., 212.])
                } else {
                    (w.rain_mm_h / 15., [10., 191., 174.])
                };
                let [r, g, b] = std::array::from_fn(|c| {
                    let base = [23., 44., 68.][c];
                    (base + (target[c] - base) * level) as u8
                });
                writeln!(
                    out,
                    r##"<rect x="{}" y="{}" width="10" height="10" fill="#{r:02x}{g:02x}{b:02x}"/>"##,
                    i * 10,
                    j * 10
                )?;
            }
        }
        for x in (0..=500).step_by(100) {
            writeln!(
                out,
                r#"<path d="M{x} 0v500M0 {x}h500" stroke="white" opacity=".35"/>"#
            )?;
        }
        for j in (25..500).step_by(50) {
            for i in (25..500).step_by(50) {
                let v = sky
                    .wind
                    .sample(Vec3::new((i - 250) as f32, 2., (j - 250) as f32));
                let (dx, dz) = (v.x() * 3., v.z() * 3.);
                if dx * dx + dz * dz > 0.01 {
                    writeln!(
                        out,
                        r##"<path d="M{i} {j}l{dx:.2} {dz:.2}" stroke="#fff" stroke-width="1.5" marker-end="url(#tip)"/>"##
                    )?;
                }
            }
        }
        writeln!(
            out,
            r#"<text y="524">X −250 m</text><text x="500" y="524" text-anchor="end">+250 m</text></g>"#
        )?;
    }
    writeln!(
        out,
        r##"<path d="M40 660h30" stroke="#fff" stroke-width="1.5" marker-end="url(#tip)"/><text x="84" y="665">風向・風速　10 m/s</text><text x="1080" y="665" text-anchor="end">上が北（−Z）</text></svg>"##
    )
}
