//! The order below is shared by dispatch reservation and graph recording.
//! Program storage stays contiguous for bulk preparation by the runtime.
use super::{
    DdgiBuffers, DdgiTracking,
    kernels::{Profile, Source},
};
use crate::core::{
    graph::{Binding, BindingResource, BufferHandle, Graph, GraphError, ImageView},
    program::{ManagedProgram, ShaderImportError},
};

/// Identifies a dispatch independently of the current set of enabled passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DdgiPass {
    Prepare,
    Variability,
    SelectRegional,
    Relocate,
    Commit,
    Trace,
    Integrate,
    Sample,
    Publish,
    Pilot,
    FilterX,
    FilterY,
    Guide,
    Proxy,
    StaticWalk,
    DynamicWalk,
    DynamicTrace,
    Resolve,
}

impl DdgiPass {
    pub fn name(self) -> &'static str {
        use DdgiPass::*;
        match self {
            Prepare => "prepare DDGI slots",
            Variability => "reduce DDGI probe variability",
            SelectRegional => "select regional DDGI updates",
            Relocate => "evaluate DDGI placement",
            Commit => "commit DDGI placement",
            Trace => "trace DDGI rays",
            Integrate => "integrate DDGI probes",
            Sample => "sample DDGI receivers",
            Publish => "publish DDGI irradiance",
            Pilot => "trace paired ADGI pilots",
            FilterX => "filter ADGI changes along X",
            FilterY => "filter ADGI changes along Y",
            Guide => "build ADGI directional guides",
            Proxy => "reduce ADGI dynamic proxies",
            StaticWalk => "trace ADGI static chains",
            DynamicWalk => "select ADGI dynamic octants",
            DynamicTrace => "trace ADGI dynamic octants",
            Resolve => "resolve ADGI directional caches",
        }
    }
}

fn update_order(tracking: Option<DdgiTracking>) -> impl Iterator<Item = DdgiPass> {
    use DdgiPass::*;
    let prepare: &[DdgiPass] = match tracking {
        None => &[],
        Some(c) if c.regional() => &[Prepare, SelectRegional],
        Some(c) if c.observes() => &[Variability, Prepare],
        Some(_) => &[Prepare],
    };
    let lighting: &[DdgiPass] = if tracking.is_some_and(DdgiTracking::adaptive) {
        &[
            Pilot,
            FilterX,
            FilterY,
            Guide,
            Proxy,
            StaticWalk,
            DynamicWalk,
            DynamicTrace,
            Resolve,
        ]
    } else {
        &[Trace, Integrate]
    };
    prepare
        .iter()
        .copied()
        .chain([Relocate, Commit])
        .chain(lighting.iter().copied())
}

pub(super) struct Plan {
    pub programs: Vec<ManagedProgram>,
    updates: Vec<Dispatch>,
    pub sample: Dispatch,
    pub publish: Dispatch,
}

pub(super) struct Dispatch {
    pass: DdgiPass,
    program: usize,
    inputs: Box<[Source]>,
}

#[derive(Clone, Copy)]
pub(super) enum Inputs {
    Update(Option<BufferHandle>, Option<BufferHandle>),
    Sample(BufferHandle, BufferHandle),
    Publish(ImageView),
}

// Regional trace can also bind a surface mask and diagnostic counters.
pub(super) const MAX_BINDINGS: usize = 7;

impl Plan {
    pub fn prepare(profile: &Profile<'_>) -> Result<Self, ShaderImportError> {
        let mut programs = Vec::new();
        let mut compile = |pass| {
            let (compiled, inputs) = profile.compile(pass)?;
            let program = programs.len();
            programs.push(compiled);
            Ok::<_, ShaderImportError>(Dispatch {
                pass,
                program,
                inputs,
            })
        };
        let updates = update_order(profile.tracking)
            .map(&mut compile)
            .collect::<Result<_, _>>()?;
        let sample = compile(DdgiPass::Sample)?;
        let publish = compile(DdgiPass::Publish)?;
        Ok(Self {
            programs,
            updates,
            sample,
            publish,
        })
    }

    pub fn get(&self, pass: DdgiPass) -> Option<&ManagedProgram> {
        let step = match pass {
            DdgiPass::Sample => &self.sample,
            DdgiPass::Publish => &self.publish,
            _ => self.updates.iter().find(|s| s.pass == pass)?,
        };
        Some(&self.programs[step.program])
    }

    pub fn entry(&self, step: &Dispatch) -> (&'static str, &ManagedProgram) {
        (step.pass.name(), &self.programs[step.program])
    }

    pub fn update_programs(&self) -> impl Iterator<Item = (&'static str, &ManagedProgram)> {
        self.updates.iter().map(|step| self.entry(step))
    }

    pub fn update(
        &self,
        graph: &mut Graph,
        buffers: DdgiBuffers,
        history: Option<BufferHandle>,
        wet: Option<BufferHandle>,
    ) -> Result<(), GraphError> {
        for step in &self.updates {
            self.record(step, graph, buffers, Inputs::Update(history, wet))?;
            if step.pass == DdgiPass::Commit {
                graph.export_buffer(buffers.placement)?;
            }
        }
        Ok(())
    }

    pub fn record(
        &self,
        step: &Dispatch,
        graph: &mut Graph,
        b: DdgiBuffers,
        inputs: Inputs,
    ) -> Result<(), GraphError> {
        let (name, program) = self.entry(step);
        // Both arrays come from the same kernel slots. Only the graph-local
        // handles change per frame. No heap or additional resource lookups.
        let mut bindings = [Binding {
            group: 0,
            binding: 0,
            resource: BindingResource::Buffer {
                buffer: b.frame,
                offset: 0,
                size: 0,
            },
        }; MAX_BINDINGS];
        for ((dst, source), layout) in bindings
            .iter_mut()
            .zip(&step.inputs)
            .zip(program.bindings())
        {
            dst.binding = layout.binding;
            let buffer = match (source, inputs) {
                (Source::World, _) => b.world,
                (Source::Frame | Source::Header, _) => b.frame,
                (Source::Atlas, _) => b.atlas,
                (Source::Rays | Source::Selection, _) => b.rays,
                (Source::Placement, _) => b.placement,
                (Source::History, Inputs::Update(Some(history), _)) => history,
                (Source::Wet, Inputs::Update(_, Some(wet))) => wet,
                (Source::Receivers, Inputs::Sample(receivers, _)) => receivers,
                (Source::Samples, Inputs::Sample(_, samples)) => samples,
                (Source::Image, Inputs::Publish(view)) => {
                    dst.resource = BindingResource::ImageView(view);
                    continue;
                }
                _ => return Err(GraphError::invalid_input("missing DDGI dispatch input")),
            };
            dst.resource = BindingResource::Buffer {
                buffer,
                offset: 0,
                size: layout.min_size,
            };
        }
        graph.dispatch(name, program, &bindings[..step.inputs.len()])?;
        Ok(())
    }
}
