//! Record exact draw membership as the host emits the scene, before sorting,
//! culling and instance batching. A stand is a group, never its first tree.
use super::{LodView, RenderObject, Result, View};
use sashiko_qa_core::Part;
use std::cell::RefCell;

pub(super) type Parts = RefCell<Vec<Part>>;

impl View {
    pub(in crate::desktop) fn enable_quality(&mut self) {
        self.parts = Some(Parts::default());
    }
    pub(in crate::desktop) fn take_parts(&mut self) -> Vec<Part> {
        self.parts.as_ref().unwrap().take()
    }
}

impl LodView<'_> {
    pub(super) fn tag(
        &self,
        objects: &[RenderObject],
        first: usize,
        name: impl FnOnce() -> (String, String),
        lod: impl Fn(&RenderObject) -> Option<u8>,
        morph: Option<u8>,
    ) {
        let Some(parts) = self.parts else { return };
        if first == objects.len() {
            return;
        }
        let (object, source) = name();
        let mut parts = parts.borrow_mut();
        for (i, o) in objects[first..].iter().enumerate() {
            if !o.camera_visible {
                continue;
            }
            parts.push(Part {
                token: (first + i + 1) as u32,
                object: object.clone(),
                source: source.clone(),
                part: format!("{i}"),
                lod: lod(o),
                coverage: o.transform.capture_coverage(),
                casts_shadow: o.casts_shadow,
                morph,
            });
        }
    }
    pub(super) fn terrain(
        &self,
        objects: &[RenderObject],
        first: usize,
        region: sashiko::streaming::RegionId,
        morph: Option<u8>,
    ) {
        let (x, z) = (region.x, region.z);
        self.tag(
            objects,
            first,
            || {
                (
                    format!("terrain/{x}/{z}"),
                    format!("landscape cell x={x} z={z}"),
                )
            },
            |_| Some(u8::from(morph.is_none())),
            morph,
        )
    }
    pub(super) fn finish_tags(&self, objects: &mut [RenderObject]) -> Result<()> {
        let Some(parts) = self.parts else {
            return Ok(());
        };
        let parts = parts.borrow();
        let mut assigned = 0;
        for (i, o) in objects.iter_mut().enumerate() {
            if !o.camera_visible {
                continue;
            }
            let token = u32::try_from(i + 1)?;
            if parts.get(assigned).is_none_or(|p| p.token != token) {
                return Err(format!("no placement for camera draw {i}").into());
            }
            o.transform = o.transform.with_capture_token(token)?;
            assigned += 1;
        }
        if assigned != parts.len() {
            return Err("overlapping camera placement records".into());
        }
        Ok(())
    }
}
