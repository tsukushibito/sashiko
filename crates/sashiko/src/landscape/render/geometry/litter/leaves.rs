//! Press down the overlapping parts of older leaves. Use a soft footprint
//! in the leaf's own frame so its neighbour can drape over one edge.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Leaf {
    center: Vec3,
    up: Vec3,
    seed: u32,
    along: Vec3,
    length: f32,
    width: f32,
    bend: f32,
}

impl Leaf {
    pub(super) fn new(center: Vec3, up: Vec3, seed: u32) -> Self {
        let along = axis(TAU * unit(seed ^ 41));
        let length = 0.027 + 0.058 * unit(seed ^ 24);
        let width = length * (0.32 + 0.31 * unit(seed ^ 75));
        let bend = 0.53 * (unit(seed ^ 123) - 0.5);
        Self {
            center,
            up,
            seed,
            along,
            length,
            width,
            bend,
        }
    }

    fn footprint(&self, p: Vec3) -> f32 {
        let delta = p - self.center;
        let v = delta.dot(self.along) / self.length;
        let u = delta.dot(across(self.along)) / self.width - self.bend * v * v;
        let r = (v - 0.1).powi(2) + u * u;
        let t = (1.44 - r).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}

impl Scatter<'_> {
    pub(super) fn leaves(&mut self, stack: &[Leaf]) -> Result<()> {
        for (i, leaf) in stack.iter().enumerate() {
            self.leaf(*leaf, &stack[..i], &stack[i + 1..])?;
        }
        Ok(())
    }

    fn leaf(&mut self, leaf: Leaf, below: &[Leaf], above: &[Leaf]) -> Result<()> {
        let Leaf {
            center,
            up,
            seed,
            along,
            length,
            width,
            bend,
        } = leaf;
        let tile = 16 + (seed & 15);
        let side = across(along);
        let roll = 0.32 * (unit(seed ^ 14) - 0.5);
        let curl = unit(seed ^ 47).powi(2);
        let fold = 0.02 + 0.30 * curl;
        let tip = 0.01 + 0.25 * unit(seed ^ 85).powi(3);
        let strips: &[f32] = if length > 0.051 {
            &[-1., -0.46, 0., 0.46, 1.]
        } else {
            &[-1., 0., 1.]
        };
        let stride = strips.len() as u32;
        let k = self.mesh.vertices.len() as u32;
        // The low point of the rib touches the soil. Each side then curls
        // away from it by a different amount, more strongly on dry leaves.
        for (i, v) in [-1_f32, -0.67, -0.22, 0.24, 0.69, 1.]
            .into_iter()
            .enumerate()
        {
            let arch = v + 0.22;
            let rib = length * tip * (0.40 * arch.powi(2));
            let twist = roll * arch;
            for &u in strips {
                let wrinkle = unit(seed ^ (31 + i as u32) ^ u.to_bits()) - 0.5;
                let x = u + bend * v * v;
                let p = center + along * (v * length) + side * (x * width);
                let turn = fold + twist * u + (0.09 + 0.17 * curl) * wrinkle;
                let depth: f32 = below.iter().map(|l| l.footprint(p)).sum();
                let free = 1. - above.iter().map(|l| l.footprint(p)).fold(0_f32, f32::max);
                let height =
                    0.00028 + 0.00145 * depth + free * (rib + width * u * u * turn).max(0.);
                let n = up
                    - side * free * (2.0 * u * turn.max(0.) + twist * 0.51)
                    - along * free * (tip * 0.80 * arch + roll * u * (width / length));
                self.add(p, height, n, side, uv(tile, u, v))?;
            }
            if i > 0 {
                for start in 0..stride - 1 {
                    self.quad(k + (i as u32 - 1) * stride + start, stride);
                }
            }
        }
        Ok(())
    }
}
