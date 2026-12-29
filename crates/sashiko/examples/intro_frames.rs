//! Pipe the actual startup rasterizer to tools/sashiko-intro/prepare.py.
use sashiko::intro::Intro;
use std::{
    io::{self, Write},
    time::Duration,
};

fn main() -> io::Result<()> {
    let mut logo = Intro::new([1920, 1080]);
    let mut out = io::stdout().lock();
    let mut row = [0; 1920 * 4];
    for frame in 0..168 {
        let time = Duration::from_secs_f64(frame as f64 / 60.);
        for line in logo.draw(time).as_chunks::<1920>().0 {
            for (dst, pixel) in row.as_chunks_mut::<4>().0.iter_mut().zip(line) {
                dst.copy_from_slice(&pixel.to_le_bytes());
            }
            out.write_all(&row)?;
        }
    }
    Ok(())
}
