//! Conversion of linear Rec.709 colors for scene lights and emissive surfaces.
use sashiko_renderer_core::graph::GraphError;

/// Scale a nonnegative linear Rec.709 tint so its luminance (Y) equals the
/// requested photometric magnitude. Use the same convention for lux, cd and nits.
pub fn photometric_rgb(tint: [f32; 3], magnitude: f32) -> Result<[f32; 3], GraphError> {
    scaled_rgb(tint, f64::from(magnitude))
}

pub(crate) fn scaled_rgb(tint: [f32; 3], magnitude: f64) -> Result<[f32; 3], GraphError> {
    if !magnitude.is_finite() || magnitude < 0. || tint.iter().any(|&v| !v.is_finite() || v < 0.) {
        return Err(GraphError::invalid_input(
            "photometric color and magnitude must be finite and nonnegative",
        ));
    }
    if magnitude == 0. {
        return Ok([0.; 3]);
    }
    let [r, g, b] = tint.map(f64::from);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if y == 0. {
        return Err(GraphError::invalid_input(
            "positive light needs a nonblack tint",
        ));
    }
    let rgb = tint.map(|v| (f64::from(v) * magnitude / y) as f32);
    if !rgb.iter().all(|v| v.is_finite()) {
        return Err(GraphError::invalid_input(
            "photometric RGB exceeds float range",
        ));
    }
    Ok(rgb)
}
