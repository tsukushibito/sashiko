//! Projection samples are expressed in the pixel grid that rasterized them.
use crate::pbr::ViewInput;
use sashiko_renderer_core::graph::GraphError;

/// Subpixel projection for one submission. The pattern expands with the
/// number of output pixels per input pixel, up to four interleaved strata.
#[derive(Clone, Copy, Debug)]
pub struct TemporalJitter {
    pub(super) render: [u32; 2],
    pub(super) display: [u32; 2],
    offset: [f32; 2],
    pub(super) delta: [f32; 2],
}

impl TemporalJitter {
    /// Use the same frame index for retries. The previous phase is assumed
    /// to be the preceding frame at the same resolution.
    pub fn new(render: [u32; 2], display: [u32; 2], frame: u64) -> Result<Self, GraphError> {
        if render.contains(&0) || display.contains(&0) {
            return Err(GraphError::invalid_input("empty temporal viewport"));
        }
        let area = |e: [u32; 2]| f64::from(e[0]) * f64::from(e[1]);
        let ratio = area(display) / area(render);
        let phases = if ratio <= 1. {
            8
        } else if ratio <= 2.5 {
            16
        } else if ratio <= 4.5 {
            32
        } else if ratio <= 9.5 {
            64
        } else {
            128
        };
        let offset = sample(frame, phases);
        let previous = sample(frame.wrapping_sub(1), phases);
        Ok(Self {
            render,
            display,
            offset,
            delta: std::array::from_fn(|i| previous[i] - offset[i]),
        })
    }

    /// Use an application-supplied sample location, in render pixels
    /// relative to the pixel centre. On subsequent frames supply the
    /// last accepted sample with [Self::with_previous].
    pub fn from_offset(
        render: [u32; 2],
        display: [u32; 2],
        offset: [f32; 2],
    ) -> Result<Self, GraphError> {
        if render.contains(&0)
            || display.contains(&0)
            || !offset.iter().all(|v| (-0.5..=0.5).contains(v))
        {
            return Err(GraphError::invalid_input(
                "invalid temporal sample location",
            ));
        }
        Ok(Self {
            render,
            display,
            offset,
            delta: [0.; 2],
        })
    }

    /// Supply the actual accepted projection after a render-size change
    /// or a discontinuity in the index. Motion uses *current* pixel units.
    pub fn with_previous(mut self, previous: Self) -> Self {
        self.delta = std::array::from_fn(|i| {
            previous.offset[i] * (self.render[i] as f32 / previous.render[i] as f32)
                - self.offset[i]
        });
        self
    }

    /// Shift of the projected geometry in render pixels.
    pub fn offset(self) -> [f32; 2] {
        self.offset
    }

    /// Apply the shift to an unjittered view. Keep the stable view for
    /// visibility (with a guard band) and fitting shadow cascades.
    pub fn project(self, view: ViewInput) -> Result<ViewInput, GraphError> {
        view.jittered(self.offset, self.render)
    }
}

fn sample(index: u64, phases: usize) -> [f32; 2] {
    const OFFSETS: [[i8; 2]; 8] = [
        [1, -3],
        [-1, 3],
        [5, 1],
        [-3, -5],
        [-5, 5],
        [7, -7],
        [3, 7],
        [-7, -1],
    ];
    let i = index as usize % phases;
    if phases == 8 {
        return OFFSETS[i].map(|v| f32::from(v) / 16.);
    }
    // Every four submissions hit all quadrants. Rotate their order to
    // avoid synchronizing the pattern with a half-pixel camera pan.
    let block = i / 4;
    let quadrant = (i + block) % 4;
    let centre = [[-1., -1.], [1., 1.], [-1., 1.], [1., -1.]][quadrant];
    let stratum = (block + 3 * quadrant) % (phases / 4);
    let sub = if phases == 16 {
        [[-1i8, -3], [3, -1], [-3, 1], [1, 3]][stratum].map(|v| f32::from(v) / 16.)
    } else {
        // At a supersampled history resolution, subdivide each
        // quadrant again. A 4x enlargement gets eight observations
        // per history pixel per cycle instead of just two.
        sample(stratum as u64, phases / 4).map(|v| 0.5 * v)
    };
    [centre[0] * 0.25 + sub[0], centre[1] * 0.25 + sub[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centred_cycles_cover_each_subpixel_quadrant() {
        for (render, n) in [
            ([1920, 1080], 8),
            ([1280, 720], 16),
            ([960, 540], 32),
            ([640, 360], 64),
            ([480, 270], 128),
        ] {
            let sample = |i| {
                TemporalJitter::new(render, [1920, 1080], i)
                    .unwrap()
                    .offset()
            };
            let mut sum = [0.; 2];
            let mut counts = [0; 4];
            for i in 0..n {
                let [x, y] = sample(i);
                assert!(x.abs() < 0.5 && y.abs() < 0.5);
                assert!((0..i).all(|j| sample(j) != [x, y]));
                sum[0] += x;
                sum[1] += y;
                counts[usize::from(x > 0.) + 2 * usize::from(y > 0.)] += 1;
            }
            if n >= 64 {
                let mut cells = [0; 16];
                for i in 0..n {
                    let [x, y] = sample(i).map(|v| ((v + 0.5) * 4.) as usize);
                    cells[4 * y + x] += 1;
                }
                assert_eq!(cells, [n / 16; 16]);
            }
            assert_eq!(sum, [0., 0.]);
            assert_eq!(counts, [n / 4; 4]);
            assert_eq!(sample(0), sample(n));
        }
    }

    #[test]
    fn changed_extent_uses_the_previous_projection_in_the_new_grid() {
        let prev = TemporalJitter::new([600, 330], [1200, 660], 11).unwrap();
        let next = TemporalJitter::new([900, 495], [1200, 660], 12)
            .unwrap()
            .with_previous(prev);
        assert_eq!(
            next.delta,
            std::array::from_fn(|i| prev.offset[i] * 1.5 - next.offset[i])
        );
        assert!(TemporalJitter::new([0, 1], [1, 1], 0).is_err());
        let sample = |x| TemporalJitter::from_offset([900, 495], [1200, 660], [x, 0.5]);
        assert!(sample(f32::NAN).is_err() && sample(-0.51).is_err());
        let next = sample(0.).unwrap().with_previous(prev);
        assert_eq!(
            next.delta,
            [prev.offset[0] * 1.5, prev.offset[1] * 1.5 - 0.5]
        );
    }
}
