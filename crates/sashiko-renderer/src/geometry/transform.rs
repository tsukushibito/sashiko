//! Model transforms shared by camera, depth and motion passes.
use sashiko_renderer_core::graph::GraphError;
pub const TRANSFORM_BYTES: usize = 96;

/// One cell in a square, equally spaced texture atlas. Cell coordinates
/// are zero based, starting at the top left. Include gutters in each mip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AtlasTile(u16);

impl AtlasTile {
    /// The default tile leaves the original UVs unchanged.
    pub const FULL: Self = Self(0);

    pub fn new(side: u8, x: u8, y: u8) -> Result<Self, GraphError> {
        if side > 16 || x >= side || y >= side {
            return Err(GraphError::invalid_input(
                "atlas cell outside a 1..=16 grid",
            ));
        }
        if side == 1 {
            return Ok(Self::FULL);
        }
        Ok(Self(
            u16::from(side) << 8 | u16::from(y) << 4 | u16::from(x),
        ))
    }
}

/// A model-to-world affine transform and its inverse-transpose normal matrix.
///
/// The three rows of the affine matrix store the linear coefficients in
/// columns 0 to 2 and the translation in column 3. The encoded record also
/// carries orientation parity for mirrored material and shadow draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub(super) model: [[f32; 4]; 3],
    pub(super) normal: [[f32; 4]; 3],
}

/// Exact transform and instance controls used to compare shadow casters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShadowTransformKey {
    model: [[u32; 4]; 3],
    controls: [u32; 2],
}

impl ShadowTransformKey {
    /// Match two animation steps of a rigid leaf proxy. Retain placement
    /// and all controls except XZ shear about local Y and VSM coverage.
    /// Atlas and terrain controls require a complete update.
    pub fn foliage_base(mut self) -> Option<Self> {
        if !(0.0..1.0).contains(&f32::from_bits(self.controls[1])) {
            return None;
        }
        self.model[0][1] = 0;
        self.model[2][1] = 0;
        self.controls[1] = 0;
        Some(self)
    }
}

impl Transform {
    pub const IDENTITY: Self = Self {
        model: IDENTITY_ROWS,
        normal: IDENTITY_NORMAL_ROWS,
    };

    /// Prepare a finite, invertible transform.
    /// Establish the normal transform when model data is created or updated.
    /// Reject determinants whose sign cannot be resolved in f64.
    pub fn new(rows: [[f32; 4]; 3]) -> Result<Self, GraphError> {
        if !rows.iter().flatten().all(|value| value.is_finite()) {
            return Err(GraphError::invalid_input(
                "transform must have finite coefficients",
            ));
        }
        // Use wider intermediates so small or large finite f32 scales do not
        // overflow or underflow in the determinant calculation itself.
        let [a, b, c] = rows.map(|[x, y, z, _]| [x, y, z].map(f64::from));
        let cofactors = [cross(b, c), cross(c, a), cross(a, b)];
        let terms: [f64; 3] = std::array::from_fn(|axis| a[axis] * cofactors[0][axis]);
        let determinant = terms.iter().sum::<f64>();
        // The initial f32 products are exact in f64. Bound rounding in
        // the differences, final products and sums before trusting a sign.
        let error = terms.into_iter().map(f64::abs).sum::<f64>() * (8.0 * f64::EPSILON);
        if determinant.abs() <= error {
            return Err(GraphError::invalid_input(
                "transform must have a reliably nonzero determinant",
            ));
        }
        let mut normal = cofactors.map(|row| {
            let [x, y, z] = row.map(|value| (value / determinant) as f32);
            [x, y, z, 0.0]
        });
        normal[0][3] = determinant.signum() as f32;
        if !normal.iter().flatten().all(|value| value.is_finite()) {
            return Err(GraphError::invalid_input(
                "inverse-transpose coefficients must fit f32",
            ));
        }
        Ok(Self {
            model: rows,
            normal,
        })
    }

    /// Move an already prepared rigid instance. Its normal matrix and
    /// per-instance controls are independent of the translation.
    pub fn with_translation(mut self, position: [f32; 3]) -> Result<Self, GraphError> {
        if !position.into_iter().all(f32::is_finite) {
            return Err(GraphError::invalid_input("nonfinite translation"));
        }
        for (row, value) in self.model.iter_mut().zip(position) {
            row[3] = value;
        }
        Ok(self)
    }

    /// Transform a local point into render-world coordinates.
    pub fn transform_point(self, p: [f32; 3]) -> [f32; 3] {
        self.model
            .map(|[x, y, z, t]| x * p[0] + y * p[1] + z * p[2] + t)
    }

    /// Apply the inverse transpose. Normalize the result before using it as a direction.
    pub fn transform_normal(self, n: [f32; 3]) -> [f32; 3] {
        self.normal
            .map(|[x, y, z, _]| x * n[0] + y * n[1] + z * n[2])
    }

    /// Enclose the transformed mesh, including FP32 vertex arithmetic error.
    /// Overflow returns `None` so a culler can conservatively retain the draw.
    pub fn bounds(self, local: super::Bounds) -> Option<super::Bounds> {
        let min = local.min().map(f64::from);
        let max = local.max().map(f64::from);
        let mut lower = [0.; 3];
        let mut upper = [0.; 3];
        for (row, coefficients) in self.model.iter().enumerate() {
            let translation = f64::from(coefficients[3]);
            let mut lo = translation;
            let mut hi = translation;
            let mut magnitude = translation.abs();
            for col in 0..3 {
                let a = f64::from(coefficients[col]) * min[col];
                let b = f64::from(coefficients[col]) * max[col];
                lo += a.min(b);
                hi += a.max(b);
                magnitude += a.abs().max(b.abs());
            }
            let margin = magnitude * 8. * f64::from(f32::EPSILON) + f64::from(f32::MIN_POSITIVE);
            lower[row] = ((lo - margin) as f32).next_down();
            upper[row] = ((hi + margin) as f32).next_up();
        }
        super::Bounds::new(lower, upper).ok()
    }

    pub fn columns(self) -> [[f32; 4]; 4] {
        std::array::from_fn(|col| {
            [
                self.model[0][col],
                self.model[1][col],
                self.model[2][col],
                if col == 3 { 1.0 } else { 0.0 },
            ]
        })
    }

    /// The validated model rows uniquely determine the derived normal matrix.
    pub fn model_key(self) -> [[u32; 4]; 3] {
        self.model.map(|row| row.map(f32::to_bits))
    }

    /// Whether baking this transform into mesh positions reverses triangle winding.
    pub fn mirrored(self) -> bool {
        self.normal[0][3] < 0.
    }

    /// Set coverage for a camera LOD transition. Supply the same
    /// threshold to the fine and coarse objects and omit zero-coverage objects.
    /// Select shadow casters separately. A pair of shadow-only proxies may
    /// use [Self::with_virtual_shadow_coverage] for an independent VSM fade.
    #[must_use]
    pub fn with_lod_coverage(mut self, fine: u8, coarse: bool) -> Self {
        let higher = self.normal[1][3] as u32 & !1023;
        let low = match (coarse, fine) {
            (false, 255) | (true, 0) => 0,
            // Foliage transmits nine transition bits plus mirror parity.
            // Use the empty coarse side of a 100% fine transition, so
            // clipping the flags to ten bits never turns empty into full.
            (false, 0) => 256 | 255,
            (true, n) => 256 | u32::from(n),
            (false, n) => u32::from(n),
        };
        self.normal[1][3] = (higher | low) as f32;
        self
    }

    /// Fraction of the sky dome and direct beam intercepted by adjacent
    /// foliage (0..255, rounded to seven bits each). Use only on spray and
    /// crown-view camera draws. Custom graph materials and character stages
    /// reserve the entire word for LOD. The low ten bits retain their
    /// control, including its empty-layer code. The complete 24-bit word
    /// remains exactly representable in the existing instance row.
    #[must_use]
    pub fn with_foliage_occlusion(mut self, sky: u8, beam: u8) -> Self {
        let quantize = |v: u8| (u32::from(v) * 127 + 127) / 255;
        let low = self.normal[1][3] as u32 & 1023;
        self.normal[1][3] = (low | (quantize(sky) << 10) | (quantize(beam) << 17)) as f32;
        self
    }

    /// Apply a per-instance UV tile to the surface, camera
    /// depth and shadow passes. Replaces terrain morph or virtual shadow fade.
    /// Uses the existing fourth component, preserving the 96-byte stride.
    #[must_use]
    pub fn with_atlas_tile(mut self, tile: AtlasTile) -> Self {
        self.normal[2][3] = if tile == AtlasTile::FULL {
            0.
        } else {
            -f32::from(tile.0)
        };
        self
    }

    /// Bend in world XZ by `slope * (world_y - pivot_y)`, preserving
    /// coverage and UV controls. Compute the new normal transform once.
    pub fn shear_xz(self, pivot_y: f32, slope: [f32; 2]) -> Result<Self, GraphError> {
        let mut model = self.model;
        for (i, k) in [0, 2].into_iter().zip(slope) {
            for (v, y) in model[i][..3].iter_mut().zip(self.model[1]) {
                *v += k * y;
            }
            model[i][3] += k * (self.model[1][3] - pivot_y);
        }
        let mut changed = Self::new(model)?;
        changed.normal[1][3] = self.normal[1][3];
        changed.normal[2][3] = self.normal[2][3];
        Ok(changed)
    }

    pub fn uses_atlas(&self) -> bool {
        self.normal[2][3] < 0.
    }

    /// Compact controls for camera-depth placements. Keep parity, camera
    /// coverage and vertex/UV morph identical to the full transform page.
    /// Occlusion and light-only fades do not affect receiver grouping.
    pub fn camera_depth_controls(self) -> [u32; 2] {
        let coverage = self.normal[1][3] as u32 & 0x1ff;
        let morph = self.normal[2][3];
        let camera_morph = if morph > 0. && morph < 1. { 0. } else { morph };
        [
            u32::from(self.mirrored()) | (coverage << 1),
            camera_morph.to_bits(),
        ]
    }

    pub fn shadow_controls(self) -> u32 {
        // Patch weights use a mode outside the atlas and light-coverage
        // domains. Only the low bit is shared (mirror parity).
        if self.normal[2][3] >= 3. {
            let packed = ((self.normal[2][3] - 3.) * 1_048_576.) as u32;
            return 0x8000_0000 | (packed << 1) | u32::from(self.mirrored());
        }
        let tile = (-self.normal[2][3]) as u32;
        (tile << 1) | u32::from(self.mirrored())
    }

    /// Complementary light-space coverage for two shadow-only
    /// casters. Pass the same `fine` to both. The fine proxy covers `fine / 255`
    /// of the light texels and the coarse proxy covers the rest. Omit a caster
    /// with zero coverage. The camera, CSM, and graph materials do not apply
    /// this mask. Replaces terrain morph or atlas tile.
    #[must_use]
    pub fn with_virtual_shadow_coverage(mut self, fine: u8, coarse: bool) -> Self {
        // (0,1) is unused between negative atlas tiles and terrain morph.
        // Keep the exact threshold in the instance key so even a motionless
        // caster dirties cached pages when the observer crosses the fade.
        self.normal[2][3] = if (!coarse && fine == 255) || (coarse && fine == 0) {
            0.
        } else {
            f32::from(1 + u16::from(fine) + 256 * u16::from(coarse)) / 1024.
        };
        self
    }

    pub fn virtual_shadow_controls(self) -> u32 {
        let mode = self.normal[2][3];
        if mode > 0. && mode < 1. {
            // The low 16 bits retain the conventional atlas and parity.
            (((mode * 1024.) as u32) << 16) | u32::from(self.mirrored())
        } else {
            self.shadow_controls()
        }
    }

    /// Terrain and cascaded shadow layout. Vertices carry [parent height,
    /// planar UV scale] in UV0. The local bounds must contain both surfaces.
    /// Replaces any atlas tile or virtual shadow fade.
    #[must_use]
    pub fn with_terrain_morph(mut self, parent_weight: u8) -> Self {
        self.normal[2][3] = 1. + parent_weight as f32 / 255.;
        self
    }

    /// Rigid terrain patch with XZ in `[0,1]` and UV0 from
    /// [super::SurfaceVertex::patch_uv]. Order the fine weights as (0,0),
    /// (1,0), (0,1), (1,1). Neighbours must share both edge weights.
    /// Replaces an atlas tile, global morph or virtual-shadow transition.
    /// Camera and shadow projections use the same five bits per corner.
    #[must_use]
    pub fn with_patch_weights(mut self, fine: [u8; 4]) -> Self {
        let packed = fine
            .into_iter()
            .rev()
            .fold(0u32, |p, w| (p << 5) | ((u32::from(w) * 31 + 127) / 255));
        self.normal[2][3] = 3. + packed as f32 / 1_048_576.;
        self
    }

    /// Same patch positions as [Self::with_patch_weights], but emit the
    /// vertex material controls as UV0 in place of the planar coordinate.
    #[must_use]
    pub fn with_patch_controls(self, fine: [u8; 4]) -> Self {
        let mut t = self.with_patch_weights(fine);
        t.normal[2][3] += 1.;
        t
    }

    // Character vertices have ordinary UVs and no terrain morph. The shared
    // depth and shadow shaders must project them exactly like character.vert.
    pub fn without_terrain_morph(mut self) -> Self {
        self.normal[2][3] = 0.;
        self
    }

    /// Associate a frame-local nonzero QA token with this instance. Apply
    /// after deformation. The sign still carries reflection parity, so camera,
    /// depth, motion and shadow transforms keep identical geometry.
    #[cfg(feature = "quality-capture")]
    pub fn with_capture_token(mut self, token: u32) -> Result<Self, GraphError> {
        if !(1..=0x00ff_ffff).contains(&token) {
            return Err(GraphError::invalid_input(
                "expected a nonzero 24-bit capture token",
            ));
        }
        self.normal[0][3] = ((token + 1) as f32).copysign(self.normal[0][3]);
        Ok(self)
    }
    #[cfg(feature = "quality-capture")]
    pub fn capture_coverage(&self) -> u8 {
        let raw = self.normal[1][3] as u32 & 1023;
        if raw == 0 {
            255
        } else if raw & 256 != 0 {
            255 - (raw as u8)
        } else {
            raw as u8
        }
    }
    #[cfg(feature = "quality-capture")]
    pub fn has_capture_token(&self) -> bool {
        self.normal[0][3].abs() > 1.
    }

    pub fn instance_key(self) -> ([[u32; 4]; 3], [u32; 2]) {
        (
            self.model_key(),
            [self.normal[1][3].to_bits(), self.normal[2][3].to_bits()],
        )
    }

    /// Preserve the exact instance state, including light-space coverage.
    pub fn shadow_key(self) -> ShadowTransformKey {
        let (model, controls) = self.instance_key();
        ShadowTransformKey { model, controls }
    }

    /// Encode the canonical 96-byte transform record.
    pub fn encode(self) -> [u8; TRANSFORM_BYTES] {
        let mut bytes = [0; TRANSFORM_BYTES];
        for (destination, word) in bytes
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.model.into_iter().chain(self.normal).flatten())
        {
            *destination = word.to_le_bytes();
        }
        bytes
    }
}

const IDENTITY_ROWS: [[f32; 4]; 3] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

const IDENTITY_NORMAL_ROWS: [[f32; 4]; 3] =
    [[1.0, 0.0, 0.0, 1.0], IDENTITY_ROWS[1], IDENTITY_ROWS[2]];

fn cross([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> [f64; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foliage_pairing_is_limited_to_shear_and_virtual_coverage() {
        let tree = Transform::IDENTITY.with_translation([-1., 2., 3.]).unwrap();
        let base = tree.shadow_key().foliage_base();
        assert!(base.is_some());
        for coarse in [false, true] {
            let wind = tree
                .shear_xz(2., [0.13, -0.09])
                .unwrap()
                .with_virtual_shadow_coverage(155, coarse);
            assert_ne!(tree.shadow_key(), wind.shadow_key());
            assert_eq!(base, wind.shadow_key().foliage_base());
        }
        for t in [
            tree.with_translation([-1., 3., 3.]).unwrap(),
            tree.with_lod_coverage(153, false),
            tree.with_foliage_occlusion(7, 17),
        ] {
            assert_ne!(base, t.shadow_key().foliage_base());
        }
        for t in [
            tree.with_atlas_tile(AtlasTile::new(4, 0, 1).unwrap()),
            tree.with_terrain_morph(0),
            tree.with_patch_weights([80; 4]),
        ] {
            assert!(t.shadow_key().foliage_base().is_none());
        }
    }

    #[test]
    fn encode_uses_row_major_model_and_inverse_transpose() {
        let transform = Transform::new([
            [0.0, -3.0, 0.0, 4.0],
            [2.0, 0.0, 0.0, 5.0],
            [0.0, 0.0, 4.0, 6.0],
        ])
        .unwrap();
        let words: Vec<_> = transform
            .encode()
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        assert_eq!(
            words,
            [
                0.0,
                -3.0,
                0.0,
                4.0,
                2.0,
                0.0,
                0.0,
                5.0,
                0.0,
                0.0,
                4.0,
                6.0,
                0.0,
                -1.0 / 3.0,
                0.0,
                1.0,
                0.5,
                0.0,
                0.0,
                0.0,
                0.0,
                0.0,
                0.25,
                0.0,
            ]
        );
    }

    #[test]
    fn foliage_does_not_change_coverage_or_shadow_controls() {
        let base = Transform::IDENTITY.with_virtual_shadow_coverage(183, false);
        for (sky, beam) in [(0, 0), (12, 234), (255, 255), (107, 0)] {
            let tree = base.with_foliage_occlusion(sky, beam);
            assert_eq!(tree.shadow_controls(), base.shadow_controls());
            assert_eq!(tree.camera_depth_controls(), base.camera_depth_controls());
            assert_eq!(
                tree.virtual_shadow_controls(),
                base.virtual_shadow_controls()
            );
            assert_eq!(tree.with_foliage_occlusion(0, 0), base);
            for (n, coarse) in [
                (255, false),
                (0, false),
                (0, true),
                (1, true),
                (247, false),
                (255, true),
            ] {
                let level = tree.with_lod_coverage(n, coarse);
                let plain = base.with_lod_coverage(n, coarse);
                assert_eq!(level, plain.with_foliage_occlusion(sky, beam));
                assert_eq!(plain, level.with_foliage_occlusion(0, 0));
                let w = level.normal[1][3] as u32;
                // Match transformed vertices and the leaf fragment mask.
                let transition = (((w << 1) | 1) & 1023) >> 1;
                let visible = match transition {
                    0 => 255,
                    k if k & 256 != 0 => 255 - k as u8,
                    k => k as u8,
                };
                assert_eq!(visible, if coarse { 255 - n } else { n });
                for (channel, shift) in [(sky, 10), (beam, 17)] {
                    let decoded = ((w >> shift) & 127u32) as f32 / 127.;
                    assert!((decoded - f32::from(channel) / 255.).abs() <= 0.5 / 127.);
                }
                #[cfg(feature = "quality-capture")]
                assert_eq!(level.capture_coverage(), plain.capture_coverage());
            }
        }
    }

    #[test]
    fn virtual_shadow_fade_is_cache_keyed_and_independent_of_camera_coverage() {
        let base = Transform::new([[-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
            .unwrap()
            .with_lod_coverage(42, false);
        for coarse in [false, true] {
            for fine in 0..=255u8 {
                let t = base.with_virtual_shadow_coverage(fine, coarse);
                let full = fine == if coarse { 0 } else { 255 };
                let tag = if full {
                    0
                } else {
                    1 + u32::from(fine) + 256 * u32::from(coarse)
                };
                assert_eq!(t.virtual_shadow_controls(), (tag << 16) | 1);
                assert_eq!(t.shadow_controls(), base.shadow_controls());
                assert_eq!(t.camera_depth_controls(), [1 | (42 << 1), 0]);
                assert_eq!(t.instance_key() == base.instance_key(), full);
                assert_eq!(t.normal[1][3], 42.);
                assert!(!t.uses_atlas());
                if fine != 0 {
                    assert_ne!(
                        t.instance_key(),
                        base.with_virtual_shadow_coverage(fine - 1, coarse)
                            .instance_key()
                    );
                }
            }
        }
        let t = base.with_virtual_shadow_coverage(42, true);
        for other in [
            t.with_atlas_tile(AtlasTile::new(16, 15, 15).unwrap()),
            t.with_terrain_morph(127),
        ] {
            assert_eq!(other.virtual_shadow_controls(), other.shadow_controls());
            assert_eq!(other.virtual_shadow_controls() >> 16, 0);
        }
    }

    #[test]
    fn sector_corners_round_trip_in_full_and_compact_transforms() {
        let t = Transform::new([[-1., 0., 0., 0.], IDENTITY_ROWS[1], IDENTITY_ROWS[2]]).unwrap();
        for shift in 0..4 {
            for v in 0..=255u8 {
                let mut corners = [0; 4];
                corners[shift] = v;
                let a = t.with_lod_coverage(42, false).with_patch_weights(corners);
                let p = ((u32::from(v) * 31 + 127) / 255) << (5 * shift);
                assert_eq!(a.shadow_controls(), 0x8000_0001 | (p << 1));
                assert_eq!(
                    t.with_patch_controls(corners).shadow_controls(),
                    0x8020_0001 | (p << 1)
                );
                assert_eq!(a.virtual_shadow_controls(), a.shadow_controls());
                assert_eq!((a.normal[2][3] - 3.) * 1_048_576., p as f32);
                assert_eq!(a.normal[1][3], 42.);
                assert_eq!(a.camera_depth_controls(), [85, a.normal[2][3].to_bits()]);
            }
        }
        assert_eq!(
            t.with_patch_weights([255; 4]).shadow_controls(),
            0x801f_ffff
        );
    }

    #[test]
    fn atlas_cells_reuse_the_vertex_mode_word_and_preserve_parity_and_coverage() {
        for (side, x, y) in [(0, 0, 0), (17, 0, 0), (4, 4, 0), (4, 0, 4)] {
            assert!(AtlasTile::new(side, x, y).is_err());
        }
        let t = Transform::new([[-1., 0., 0., 2.], IDENTITY_ROWS[1], IDENTITY_ROWS[2]])
            .unwrap()
            .with_lod_coverage(91, true);
        let end = t.with_atlas_tile(AtlasTile::new(16, 15, 15).unwrap());
        assert_eq!(&t.encode()[..92], &end.encode()[..92]);
        assert_eq!(end.normal[2][3], -4351.);
        assert_eq!(end.shadow_controls(), (4351 << 1) | 1);
        assert_eq!(
            end.camera_depth_controls(),
            [1 | ((256 | 91) << 1), (-4351f32).to_bits()]
        );
        assert_ne!(end.instance_key(), t.instance_key());
        assert_eq!(
            end.with_atlas_tile(AtlasTile::new(1, 0, 0).unwrap())
                .encode(),
            t.encode()
        );
        assert_eq!(end.with_terrain_morph(120).shadow_controls(), 1);
    }

    #[test]
    fn shear_fixes_the_root_and_retains_atlas_and_dither_fields() {
        let t = Transform::IDENTITY
            .with_atlas_tile(AtlasTile::new(4, 2, 3).unwrap())
            .with_lod_coverage(122, false);
        let bend = t.shear_xz(2., [0.25, -0.5]).unwrap();
        assert_eq!(bend.transform_point([1., 2., 3.]), [1., 2., 3.]);
        assert_eq!(bend.transform_point([1., 6., 3.]), [2., 6., 1.]);
        assert_eq!(bend.transform_normal([1., 0., 0.]), [1., -0.25, 0.]);
        assert_eq!(t.instance_key().1, bend.instance_key().1);
        assert!(t.shear_xz(0., [0., f32::NAN]).is_err());
    }

    #[test]
    fn retains_mirror_parity_and_the_inverse_transpose() {
        let transform =
            Transform::new([[-2.0, 0.0, 0.0, 0.0], IDENTITY_ROWS[1], IDENTITY_ROWS[2]]).unwrap();
        let encoded = transform.encode();
        let words = encoded.as_chunks::<4>().0;
        assert_eq!(f32::from_le_bytes(words[12]), -0.5);
        assert_eq!(f32::from_le_bytes(words[15]), -1.0);
    }

    #[test]
    fn rejects_singular_nonfinite_and_unrepresentable_transforms() {
        for x in [0.0, f32::INFINITY, f32::NAN, f32::from_bits(1)] {
            let mut rows = IDENTITY_ROWS;
            rows[0][0] = x;
            assert!(Transform::new(rows).is_err(), "{x}");
        }
        // The third row is the sum of the first two. Rounded products
        // nevertheless give a small positive determinant without a bound.
        assert!(
            Transform::new([
                [-6_319_415.0, -4_662_252.0, 1_552_586.0, 0.0],
                [1_388_121.0, 3_836_060.0, 5_607_740.0, 0.0],
                [-4_931_294.0, -826_192.0, 7_160_326.0, 0.0],
            ])
            .is_err()
        );
    }
}
