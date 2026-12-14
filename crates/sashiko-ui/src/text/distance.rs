//! Build a padded single-channel signed Euclidean field at a fixed em.
//! Fractionally covered edge pixels seed sub-texel distances to the outline.
//! The two separable transforms are computed once per face/glyph/weight.
pub(super) const EM: f32 = 48.;
pub(super) const PAD: u32 = 6;
pub(super) const RANGE: f32 = 10.;
const FAR: f32 = 1.0e12;

struct Envelope {
    src: Vec<f32>,
    sites: Vec<usize>,
    starts: Vec<f32>,
}
impl Envelope {
    fn new(size: usize) -> Self {
        Self {
            src: vec![0.; size],
            sites: vec![0; size],
            starts: vec![0.; size + 1],
        }
    }
    // Lower envelope of the parabolas f(i) + (x-i)^2. Envelope sites
    // and intersection coordinates are strictly increasing.
    fn line(&mut self, data: &mut [f32], count: usize, stride: usize) {
        let mut top = 0usize;
        self.starts[0] = f32::NEG_INFINITY;
        self.sites[0] = 0;
        self.src[0] = data[0];
        for q in 1..count {
            self.src[q] = data[q * stride];
            let start = loop {
                let p = self.sites[top];
                let crossing =
                    ((self.src[q] - self.src[p]) / (q - p) as f32 + (q + p) as f32) * 0.5;
                if top == 0 || crossing > self.starts[top] {
                    break crossing;
                }
                top -= 1;
            };
            top += 1;
            self.starts[top] = start;
            self.sites[top] = q;
        }
        self.starts[top + 1] = f32::INFINITY;
        let mut site = 0;
        for x in 0..count {
            while self.starts[site + 1] < x as f32 {
                site += 1;
            }
            let p = self.sites[site];
            let d = x as f32 - p as f32;
            data[x * stride] = self.src[p] + d * d;
        }
    }
    fn transform(&mut self, data: &mut [f32], w: usize, h: usize) {
        for row in data.chunks_exact_mut(w) {
            self.line(row, w, 1);
        }
        for x in 0..w {
            self.line(&mut data[x..], h, w);
        }
    }
}

pub(super) fn field(size: [u32; 2], mask: &[u8]) -> ([u32; 2], Vec<u8>) {
    let dim = size.map(|v| v + 2 * PAD);
    let [w, h] = dim.map(|v| v as usize);
    let mut to_ink = vec![FAR; w * h];
    let mut to_paper = vec![0.; w * h];
    let mut scratch = Envelope::new(w.max(h));
    for (y, row) in mask.chunks_exact(size[0] as usize).enumerate() {
        for (x, &a) in row.iter().enumerate() {
            if a == 0 {
                continue;
            }
            let i = (y + PAD as usize) * w + x + PAD as usize;
            let v = a as f32 / 255. - 0.5;
            to_ink[i] = v.min(0.).powi(2);
            to_paper[i] = if a == 255 { FAR } else { v.max(0.).powi(2) };
        }
    }
    scratch.transform(&mut to_ink, w, h);
    scratch.transform(&mut to_paper, w, h);
    let sdf = to_ink
        .iter()
        .zip(to_paper)
        .map(|(ink, paper)| {
            let distance = paper.sqrt() - ink.sqrt();
            ((0.5 + distance / RANGE) * 255.).round() as u8
        })
        .collect();
    (dim, sdf)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_radial_distance_has_symmetric_guard_band() {
        let ([w, h], data) = field([1, 1], &[255]);
        let center = (w * h / 2) as usize;
        assert_eq!(data[0], 0);
        assert!(data[center] > 128 && data[center - 1] < 128);
        assert_eq!(data[center - 1], data[center + 1]);
        assert_eq!(data[center - 2], data[center + 2 * w as usize]);
        assert!(data[center - 2] < data[center - 1 - w as usize]);
        assert_eq!(field([1, 1], &[128]).1[center], 128);
    }
}
