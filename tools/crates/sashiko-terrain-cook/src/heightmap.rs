//! North-to-south vertex rows, X varying fastest. No resampling on import.
use super::*;
use std::io::Cursor;

fn samples(source: &TerrainSnapshot) -> impl Iterator<Item = f32> + '_ {
    let [w, d] = source.grid().dimensions();
    (0..d).flat_map(move |z| (0..w).map(move |x| source.vertex([x, z]).elevation))
}

pub fn raw_f32(source: &TerrainSnapshot) -> Vec<u8> {
    samples(source).flat_map(f32::to_le_bytes).collect()
}

pub fn read_f32(grid: TerrainGrid, bytes: &[u8], geology: Geology) -> io::Result<TerrainSource> {
    if bytes.len() != grid.sample_count() * 4 {
        return Err(invalid("incorrect f32 height raster length"));
    }
    raster(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes(*v)),
        geology,
    )
}

fn raster(data: impl Iterator<Item = f32>, g: Geology) -> io::Result<TerrainSource> {
    let samples: Vec<_> = data.map(|h| g.sample(h)).collect();
    if samples.iter().any(|s| !s.valid()) {
        return Err(invalid("invalid raster elevation"));
    }
    Ok(TerrainSource::Raster {
        samples: samples.into(),
    })
}

fn range([lo, hi]: [f32; 2]) -> io::Result<()> {
    if !(lo < hi && lo >= -100_000. && hi <= 100_000.) {
        return Err(invalid("heightmap needs an increasing finite interval"));
    }
    Ok(())
}

pub fn png16(source: &TerrainSnapshot, [lo, hi]: [f32; 2]) -> io::Result<Vec<u8>> {
    range([lo, hi])?;
    let [w, d] = source.grid().dimensions();
    let mut raw = Vec::with_capacity(w * d * 2);
    for h in samples(source) {
        if h < lo || h > hi {
            return Err(invalid("heightmap range would clip the surface"));
        }
        let scaled = (h as f64 - lo as f64) * 65535. / (hi as f64 - lo as f64);
        raw.extend((scaled.round() as u16).to_be_bytes());
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w as u32, d as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Sixteen);
    let mut out = encoder.write_header().map_err(io::Error::other)?;
    out.write_image_data(&raw).map_err(io::Error::other)?;
    out.finish().map_err(io::Error::other)?;
    Ok(bytes)
}

pub fn read_png16(
    grid: TerrainGrid,
    bytes: &[u8],
    [lo, hi]: [f32; 2],
    geology: Geology,
) -> io::Result<TerrainSource> {
    range([lo, hi])?;
    let mut decoder = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(io::Error::other)?;
    let info = decoder.info();
    let expected = grid.dimensions().map(|v| v as u32);
    if [info.width, info.height] != expected
        || info.bit_depth != png::BitDepth::Sixteen
        || info.color_type != png::ColorType::Grayscale
        || info.animation_control.is_some()
    {
        return Err(invalid("expected matching 16-bit grayscale heightmap"));
    }
    let mut raw = vec![0; grid.sample_count() * 2];
    let frame = decoder.next_frame(&mut raw).map_err(io::Error::other)?;
    if frame.buffer_size() != raw.len() {
        return Err(invalid("truncated heightmap"));
    }
    raster(
        raw.as_chunks::<2>().0.iter().map(|v| {
            (lo as f64 + (hi as f64 - lo as f64) * (u16::from_be_bytes(*v) as f64 / 65535.)) as f32
        }),
        geology,
    )
}
