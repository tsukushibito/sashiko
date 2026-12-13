use sashiko_audio::*;
use sashiko_audio_demo::Scene;
#[cfg(feature = "inspect")]
mod inspection;
use std::{
    fs::File,
    path::PathBuf,
    time::{Duration, Instant},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("expected exported audio directory")?,
    );
    let open = |name: &str| -> std::io::Result<AudioClip> {
        let a: Asset = serde_json::from_reader(File::open(path.join(name))?)?;
        a.validate()?;
        let f = File::open(path.join(&a.file))?;
        a.load(f)
    };
    let (mut scene, r) = Scene::new([
        open("tone.json")?,
        open("bass.json")?,
        open("pulse.json")?,
        open("pad.json")?,
    ])?;
    let mut output = AudioOutput::new(r);
    scene.update()?;
    output.connect(None)?;
    #[cfg(feature = "inspect")]
    if std::env::args_os()
        .nth(2)
        .is_some_and(|v| v == "--inspect-stdio")
    {
        return Ok(sashiko_inspect::serve_stdio(
            inspection::Performance::new(scene),
            Duration::from_millis(16),
        )?);
    }
    let start = Instant::now();
    let mut refresh = 0;
    while start.elapsed() < Duration::from_secs(12) {
        scene.update()?;
        if start.elapsed().as_secs() >= refresh {
            output.follow_default()?;
            refresh += 1;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    println!("{}", scene.audio.report());
    output.close()?;
    Ok(())
}
