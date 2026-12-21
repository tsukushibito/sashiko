//! Immutable runtime overlays. Bounds use the same finest-page coordinates
//! as PageLayout::compose (one unit per unpadded page). Edits happen at
//! revision boundaries. Worker threads only read the captured data.
use super::{PageFormat, PageKey, PageLayout, PageProducer, Source};
use crate::{ImageBlobFormat, invalid};
use std::{fmt, io, sync::Arc};

type Painter = dyn Fn([f32; 2], &mut [u8]) + Send + Sync;

#[derive(Clone)]
pub struct RuntimeLayer {
    min: [f32; 2],
    max: [f32; 2],
    paint: Arc<Painter>,
}

impl RuntimeLayer {
    /// Apply to every covered texel in stack order, including border copies.
    /// The slice is RGBA for each plane. Keep captures immutable and clone a
    /// layer unchanged to reuse pages across revisions.
    pub fn new(
        min: [f32; 2],
        max: [f32; 2],
        paint: impl Fn([f32; 2], &mut [u8]) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        if (0..2).any(|i| !min[i].is_finite() || !max[i].is_finite() || min[i] >= max[i]) {
            return Err(invalid("invalid runtime layer bounds"));
        }
        Ok(Self {
            min,
            max,
            paint: Arc::new(paint),
        })
    }

    fn contains(&self, p: [f32; 2]) -> bool {
        (0..2).all(|i| self.min[i] <= p[i] && p[i] <= self.max[i])
    }

    /// Conservative per-mip footprint. A wrapped interval may straddle zero
    /// or cover the whole axis (a tiny mip with a full-size physical tile).
    fn intersects(&self, l: PageLayout, page: PageKey) -> bool {
        let inner = f32::from(l.inner());
        let regular = l.regular_lattice();
        (0..2).all(|i| {
            let span = l.pixels[i] as f32 / inner;
            let scale = if regular {
                (1u32 << page.mip) as f32 / inner
            } else {
                span / (l.pixels[i] >> page.mip).max(1) as f32
            };
            let first = (page.xy[i] as f32 * inner - f32::from(l.gutter)) * scale;
            let length = f32::from(l.side) * scale;
            let lo = self.min[i];
            let hi = self.max[i];
            if hi < 0. || lo > span {
                return false;
            }
            if !l.repeat[i] {
                return lo <= (first + length).clamp(0., span) && hi >= first.clamp(0., span);
            }
            let start = first.rem_euclid(span);
            length >= span || (lo <= start + length && hi >= start) || lo <= start + length - span
        })
    }
}

#[derive(Clone)]
pub struct LayerStack {
    base: Source,
    layers: Vec<RuntimeLayer>,
}

impl fmt::Debug for LayerStack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LayerStack")
            .field("layout", &self.layout())
            .field("layers", &self.layers.len())
            .finish()
    }
}

impl LayerStack {
    /// A baked archive, packed image, or procedural source can supply the base.
    pub fn new(base: Source, layers: Vec<RuntimeLayer>) -> io::Result<Self> {
        if !matches!(
            base.layout().format(),
            PageFormat::Image(ImageBlobFormat::Rgba8 | ImageBlobFormat::Rgba8Srgb)
        ) {
            return Err(invalid("runtime overlays require editable RGBA8 planes"));
        }
        Ok(Self { base, layers })
    }

    /// Start a different view of the same immutable source.
    pub fn with_layers(&self, layers: Vec<RuntimeLayer>) -> Self {
        Self {
            base: self.base.clone(),
            layers,
        }
    }

    #[cfg(test)]
    fn changed_pages(&self, previous: &Self) -> io::Result<Vec<PageKey>> {
        let changed = self.changes_from(previous)?;
        Ok(self.layout().pages().filter(|&p| changed(p)).collect())
    }
    /// Compute only at an edit boundary. A move invalidates both footprints.
    /// Equal prefix and suffix layers keep their contribution even on insert
    /// and removal. A new base requires a complete refresh.
    pub fn changes_from<'a>(
        &'a self,
        previous: &'a Self,
    ) -> io::Result<impl Fn(PageKey) -> bool + 'a> {
        let layout = self.layout();
        if layout != previous.layout() {
            return Err(invalid("changed VT dimensions require a new plan"));
        }
        let replace = !Arc::ptr_eq(&self.base, &previous.base);
        let same = |(a, b): &(&RuntimeLayer, &RuntimeLayer)| Arc::ptr_eq(&a.paint, &b.paint);
        let prefix = self
            .layers
            .iter()
            .zip(&previous.layers)
            .take_while(same)
            .count();
        let a = &self.layers[prefix..];
        let b = &previous.layers[prefix..];
        let suffix = a.iter().rev().zip(b.iter().rev()).take_while(same).count();
        let a = &a[..a.len() - suffix];
        let b = &b[..b.len() - suffix];
        Ok(move |p| replace || a.iter().chain(b).any(|l| l.intersects(layout, p)))
    }
}

impl PageProducer for LayerStack {
    fn layout(&self) -> PageLayout {
        self.base.layout()
    }

    fn produce(&self, page: PageKey, out: &mut [u8]) -> io::Result<()> {
        let layout = self.layout();
        self.base.produce(page, out)?;
        if !self.layers.iter().any(|l| l.intersects(layout, page)) {
            return Ok(());
        }
        layout.compose(page, out, |p, bytes| {
            for layer in &self.layers {
                if layer.contains(p) {
                    (layer.paint)(p, bytes);
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Blank(PageLayout);
    impl PageProducer for Blank {
        fn layout(&self) -> PageLayout {
            self.0
        }
        fn produce(&self, key: PageKey, bytes: &mut [u8]) -> io::Result<()> {
            self.0.index(key)?;
            bytes.fill(0);
            Ok(())
        }
    }

    #[test]
    fn moving_corner_tracks_both_extents_and_composes_two_planes_in_order() -> io::Result<()> {
        let layout = PageLayout::new([5, 5], 128, 2, 2)?;
        let base: Source = Arc::new(Blank(layout));
        let road = RuntimeLayer::new([0.; 2], [5.; 2], |_, c| {
            c[2] = 8;
            c[5] = 17;
        })?;
        let mark = |x: f32| {
            RuntimeLayer::new([x - 0.015; 2], [x + 0.015; 2], |_, c| {
                c[2] += c[5];
                c[5] = 0;
            })
        };
        let old = LayerStack::new(base.clone(), vec![road.clone(), mark(1.)?])?;
        let new = LayerStack::new(base.clone(), vec![road.clone(), mark(4.)?])?;
        assert!(old.changed_pages(&old.clone())?.is_empty());
        let dirty = new.changed_pages(&old)?;
        assert_eq!(dirty.iter().filter(|p| p.mip == 0).count(), 8);
        assert!(!dirty.contains(&PageKey::leaf([2, 2])));
        assert!(dirty.contains(&layout.root()));
        let mut bytes = vec![0; layout.bytes()];
        let mut other = bytes.clone();
        for key in layout.pages() {
            new.produce(key, &mut bytes)?;
            old.produce(key, &mut other)?;
            if !dirty.contains(&key) {
                assert_eq!(bytes, other);
            }
        }
        for z in 0..2 {
            for x in 0..2 {
                old.produce(PageKey::leaf([x, z]), &mut bytes)?;
                // All four copies of texel (123,123) across the page corner.
                let i = (125 - z as usize * 124) * 128 + (125 - x as usize * 124);
                assert_eq!((bytes[i * 4 + 2], bytes[(128 * 128 + i) * 4 + 1]), (25, 0));
            }
        }
        let removed = LayerStack::new(base, vec![road])?;
        assert_eq!(
            removed
                .changed_pages(&old)?
                .iter()
                .filter(|k| k.mip == 0)
                .count(),
            4
        );
        Ok(())
    }

    #[test]
    fn wrapped_partial_images_update_opposite_padding_and_reject_new_geometry() -> io::Result<()> {
        let layout = PageLayout::image(
            [481, 271],
            PageFormat::Image(ImageBlobFormat::Rgba8),
            [true, false],
        )?;
        let base: Source = Arc::new(Blank(layout));
        let old = LayerStack::new(base.clone(), vec![])?;
        let mark = RuntimeLayer::new([0., 1.3], [0.02, 1.6], |_, c| c[0] = 255)?;
        let painted = LayerStack::new(base, vec![mark])?;
        let affected = painted.changed_pages(&old)?;
        for x in [0, 3, 4] {
            assert!(affected.contains(&PageKey::leaf([x, 1])));
        }
        assert!(!affected.contains(&PageKey::leaf([1, 1])));
        let mut out = vec![0; layout.bytes()];
        painted.produce(PageKey::leaf([4, 1]), &mut out)?;
        assert!(out.contains(&255));
        let new = LayerStack::new(Arc::new(Blank(PageLayout::new([1; 2], 128, 4, 1)?)), vec![])?;
        assert!(new.changed_pages(&old).is_err());
        assert!(RuntimeLayer::new([f32::NAN, 0.], [1.; 2], |_, _| {}).is_err());
        Ok(())
    }
}
