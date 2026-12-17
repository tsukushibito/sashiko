//! The previous predicate only defers work. Only the second test against
//! depth produced by this camera can reject a draw for the whole frame.
use super::*;
use sashiko_renderer_core::graph::{
    Binding, BindingResource, BufferHandle, Graph, ImageHandle, ImageView,
};

#[derive(Clone, Copy)]
struct Span {
    handle: BufferHandle,
    bytes: usize,
}

impl Span {
    fn new(
        graph: &mut Graph,
        name: &str,
        capacity: usize,
        bytes: usize,
    ) -> Result<Self, GraphError> {
        let handle = graph.buffer(
            name,
            BufferDesc {
                size: capacity as u64,
            },
        )?;
        Ok(Self { handle, bytes })
    }

    fn upload(
        graph: &mut Graph,
        name: &str,
        capacity: usize,
        data: &[u8],
    ) -> Result<Self, GraphError> {
        let span = Self::new(graph, name, capacity, data.len())?;
        graph.upload_buffer(name, span.handle, 0, data)?;
        Ok(span)
    }

    fn at(self, binding: u32) -> Binding {
        Binding {
            group: 0,
            binding,
            resource: BindingResource::Buffer {
                buffer: self.handle,
                offset: 0,
                size: self.bytes as u64,
            },
        }
    }
}

fn image(group: u32, binding: u32, view: ImageView) -> Binding {
    Binding {
        group,
        binding,
        resource: BindingResource::ImageView(view),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Inputs {
    boxes: Span,
    heads: Span,
    transforms: Span,
}

pub(crate) struct Deferred {
    inputs: Inputs,
    flags: Span,
}

impl Frame<'_> {
    pub(crate) fn early<'a>(
        &'a mut self,
        graph: &mut Graph,
        direct: Geometry<'a>,
        transform_end: usize,
    ) -> Result<(Geometry<'a>, Option<Deferred>), GraphError> {
        let Some(previous) = self.targets.previous else {
            return Ok((direct, None));
        };
        if direct.draws.is_empty() && direct.actors.is_empty() {
            return Ok((direct, None));
        }
        let w = &mut *self.work;
        w.prepare(direct)?;
        let boxes = Span::upload(graph, BOXES, w.capacity * RECORD, w.boxes.as_flattened())?;
        let heads = Span::upload(graph, HEADS, w.capacity * 4, w.heads.as_flattened())?;
        // A world-space-only frame never reads a transform in a vertex
        // shader. Supply one initialized record for the common pack kernel.
        let transforms = match direct.transforms {
            Some(table) => Span {
                handle: table.handle,
                bytes: transform_end.next_multiple_of(w.records_per_page) * TRANSFORM_BYTES,
            },
            None => Span {
                handle: boxes.handle,
                bytes: TRANSFORM_BYTES,
            },
        };
        let inputs = Inputs {
            boxes,
            heads,
            transforms,
        };
        let (out, flags) = w.select(graph, self.targets.images, previous, inputs, None)?;
        Ok((out, Some(Deferred { inputs, flags })))
    }

    pub(crate) fn resolve<'a>(
        &'a mut self,
        graph: &mut Graph,
        depth: ImageHandle,
        direct: Geometry<'a>,
        deferred: Option<Deferred>,
    ) -> Result<Geometry<'a>, GraphError> {
        let mut source = depth;
        for (i, target) in self.targets.images.into_iter().enumerate() {
            graph.dispatch(
                REDUCE[i],
                &self.work.programs.pyramid[i],
                &[
                    image(0, 0, graph.image_view(source, 0, 0)?),
                    image(1, 0, graph.image_view(target, 0, 0)?),
                ],
            )?;
            source = target;
        }
        let Some(deferred) = deferred else {
            return Ok(direct);
        };
        let (out, _) = self.work.select(
            graph,
            self.targets.images,
            self.targets.current,
            deferred.inputs,
            Some(deferred.flags),
        )?;
        Ok(out)
    }
}

impl Workspace {
    fn select(
        &mut self,
        graph: &mut Graph,
        images: [ImageHandle; 2],
        view: Projection,
        inputs: Inputs,
        prior: Option<Span>,
    ) -> Result<(Geometry<'_>, Span), GraphError> {
        let mut words = [0f32; VIEW / 4];
        words[..16].copy_from_slice(view.matrix.as_flattened());
        words[16..18].copy_from_slice(&view.extent.map(|x| x as f32));
        let camera = Span::upload(
            graph,
            CAMERA,
            VIEW,
            words.map(f32::to_le_bytes).as_flattened(),
        )?;
        let n = self.boxes.len();
        let flags = Span::new(graph, FLAGS, self.capacity * RESULT, n * RESULT)?;
        let grid = [(n / GROUP) as u32, 1];
        let fine = image(0, 2, graph.image_view(images[0], 0, 0)?);
        let coarse = image(0, 3, graph.image_view(images[1], 0, 0)?);
        if let Some(early) = prior {
            graph.dispatch_buffer_grid(
                RETEST,
                &self.programs.retest,
                &[
                    camera.at(0),
                    inputs.boxes.at(1),
                    fine,
                    coarse,
                    early.at(4),
                    flags.at(5),
                ],
                grid,
            )?;
        } else {
            graph.dispatch_buffer_grid(
                EARLY,
                &self.programs.early,
                &[camera.at(0), inputs.boxes.at(1), fine, coarse, flags.at(5)],
                grid,
            )?;
        }
        let bytes = |count: usize| count.next_multiple_of(self.records_per_page) * TRANSFORM_BYTES;
        let packed = Span::new(graph, TRANSFORMS, bytes(self.capacity), bytes(n))?;
        // The batch retains the first template list between the two calls.
        self.append_templates()?;
        let commands = self.heads.len() * if prior.is_some() { 2 } else { 1 };
        let counts = Span::new(
            graph,
            COUNTS,
            2 * self.capacity * 4,
            commands.next_multiple_of(GROUP) * 4,
        )?;
        graph.dispatch(
            PACK,
            &self.programs.pack,
            &[
                flags.at(0),
                inputs.heads.at(1),
                inputs.transforms.at(2),
                packed.at(3),
                counts.at(4),
            ],
        )?;
        self.args.clear();
        #[cfg(any(test, feature = "quality-capture"))]
        if prior.is_some() {
            self.capture = Some((
                flags.handle,
                self.bounds.len() + self.character_bounds.len(),
            ));
        }
        self.args
            .extend(self.batch.encode(graph, ENCODE, counts.handle)?.commands());
        let (args, recovered) = self.args.split_at(self.heads.len());
        Ok((
            Geometry {
                draws: &self.draws,
                actors: &self.actors,
                transforms: Some(InstanceBuffer {
                    handle: packed.handle,
                    page_bytes: (self.records_per_page * TRANSFORM_BYTES) as u64,
                }),
                args,
                recovered,
            },
            flags,
        ))
    }
}
