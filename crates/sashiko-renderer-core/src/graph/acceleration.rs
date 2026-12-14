use super::{
    AccessPurpose, Graph, GraphCapacityKind, GraphError, Operation, PassHandle,
    builder::{read, write},
};
use crate::acceleration::{Command, Inputs};

impl Graph {
    pub(crate) fn check_as_dependency(
        &self,
        pass: PassHandle,
        additional: usize,
    ) -> Result<(), GraphError> {
        self.pass_id(pass)?;
        let limit = self.data().capacity.dependencies;
        let n = self.data().dependencies.len() + additional;
        if n > limit {
            return Err(GraphError::capacity_error(
                GraphCapacityKind::Dependencies,
                limit,
                Some(n),
            ));
        }
        Ok(())
    }
    pub(crate) fn acceleration(
        &mut self,
        name: &str,
        cmd: Command,
    ) -> Result<PassHandle, GraphError> {
        self.data_mut().builds_as = true;
        self.build_pass(name, |g| {
            let start = g.data().accesses.len();
            let mut input = |id, len| {
                let r = g.buffer_range(id, 0, len, false)?;
                g.append_accesses([read(id, r, AccessPurpose::AccelerationInput)])
            };
            match cmd.inputs {
                Inputs::Mesh {
                    layout: m,
                    vertices,
                    indices,
                } => {
                    input(vertices, u64::from(m.stride) * u64::from(m.vertices))?;
                    input(indices, u64::from(m.triangles) * 12)?;
                }
                Inputs::Scene { instances, count } => {
                    input(instances, u64::from(count.max(1)) * 64)?;
                }
                Inputs::Compact => {}
            }
            if let Some(id) = cmd.query {
                g.append_accesses([write(id, 0..8, AccessPurpose::CopyDestination)])?;
            }
            // The pool exports an immutable result for subsequent frames, even
            // for budgeted builds which cannot feed a TLAS until a later graph.
            Ok((
                Operation::Acceleration(cmd),
                start..g.data().accesses.len(),
                true,
            ))
        })
    }
}
