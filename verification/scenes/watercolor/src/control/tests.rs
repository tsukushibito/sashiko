use super::Map;
use std::io::Cursor;

fn encode(color: png::ColorType, bit: png::BitDepth, bytes: &[u8]) -> Vec<u8> {
    let mut buffer = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buffer, 2, 1);
        encoder.set_color(color);
        encoder.set_depth(bit);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut w = encoder.write_header().unwrap();
        w.write_image_data(bytes).unwrap();
        w.finish().unwrap();
    }
    buffer
}

#[test]
fn mask_retains_all_four_independent_channels_including_under_zero_alpha() {
    let bytes = [255, 17, 211, 0, 92, 127, 3, 63];
    let png = encode(png::ColorType::Rgba, png::BitDepth::Eight, &bytes);
    let map = Map::decode(Cursor::new(png)).unwrap();
    assert_eq!(map.size, [2, 1]);
    assert_eq!(map.bytes, bytes);
}

#[test]
fn reject_missing_alpha_or_wrong_bit_depth() {
    for png in [
        encode(png::ColorType::Rgb, png::BitDepth::Eight, &[0; 6]),
        encode(png::ColorType::Rgba, png::BitDepth::Sixteen, &[0; 16]),
    ] {
        assert!(Map::decode(Cursor::new(png)).is_err());
    }
}
