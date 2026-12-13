use super::*;
use sashiko_renderer_core::graph::{Attachment, LoadOp, StoreOp};
/// Match the auxiliary MRTs to the selected opaque lighting variant. Coverage
/// and alpha testing are identical to the scene, including normal maps.
pub(crate) struct Surface {
    attachments: [Attachment<[f32; 4]>; 4],
    count: usize,
}
impl Surface {
    pub(crate) fn new(
        g: &mut Graph,
        hdr: Attachment<[f32; 4]>,
        count: usize,
    ) -> Result<Self, GraphError> {
        let mut attachments = [hdr; 4];
        let d = g.image_desc(hdr.view.image())?;
        for (i, &name) in PLANES.iter().enumerate().take(count) {
            let image = g.image(name, d)?;
            attachments[i + 1] = Attachment {
                view: g.image_view(image, 0, 0)?,
                load: LoadOp::Clear([0.; 4]),
                store: StoreOp::Store,
            };
        }
        Ok(Self { attachments, count })
    }
    pub(crate) fn colors(&self) -> &[Attachment<[f32; 4]>] {
        &self.attachments[..=self.count]
    }
    pub(crate) fn finish(
        &self,
        g: &mut Graph,
        depth: ImageHandle,
        post: Option<PostProcessFrame<'_>>,
    ) -> Result<ImageHandle, GraphError> {
        let image = |i: usize| self.attachments[i].view.image();
        let hdr = image(0);
        if self.count > 0
            && let Some(p) = post
        {
            let color = p.gtao(g, hdr, depth, image(1), image(2))?;
            if self.count == 3 {
                return p.reflections(g, color, depth, image(1), image(3));
            }
            return Ok(color);
        }
        Ok(hdr)
    }
}
