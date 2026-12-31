use crate::*;

/// Fold static choices before allocating slots. Do not fold a mutable factor
/// merely because its default happens to be zero.
pub(super) struct Plan {
    pub order: Vec<usize>,
    pub alias: Vec<usize>,
}
impl Plan {
    pub fn new(graph: &MaterialGraph) -> Self {
        let mut alias = Vec::with_capacity(graph.nodes.len());
        for (i, node) in graph.nodes.iter().enumerate() {
            let id = match node {
                Node::Layer { base, layer }
                    if match layer {
                        Layer::Coat(c) => c.weight.is_fixed_zero(),
                        Layer::Sheen(s) => s.color.is_fixed_zero(),
                        Layer::MicroVisibility { .. }
                        | Layer::Decals { .. }
                        | Layer::GroundCover { .. }
                        | Layer::GroundPages { .. }
                        | Layer::Mineral { .. } => false,
                    } =>
                {
                    alias[base.0]
                }
                Node::Mix { a, b, weight } | Node::Blend { a, b, weight } => {
                    if alias[a.0] == alias[b.0] || weight.is_fixed_zero() {
                        alias[a.0]
                    } else if *weight == Scalar::fixed(1.) {
                        alias[b.0]
                    } else {
                        i
                    }
                }
                _ => i,
            };
            alias.push(id)
        }
        // Visit inputs in port order, regardless of their order in the
        // authoring file. An explicit stack also handles long dependency chains.
        let mut order = Vec::new();
        let mut used = vec![false; graph.nodes.len()];
        let mut stack = vec![(alias[graph.output.0], false)];
        while let Some((i, ready)) = stack.pop() {
            if ready {
                order.push(i);
                continue;
            }
            if std::mem::replace(&mut used[i], true) {
                continue;
            }
            stack.push((i, true));
            match &graph.nodes[i] {
                Node::Layer { base, .. } => stack.push((alias[base.0], false)),
                Node::Mix { a, b, .. } | Node::Blend { a, b, .. } => {
                    stack.push((alias[b.0], false));
                    stack.push((alias[a.0], false));
                }
                Node::Surface { .. } => (),
            }
        }
        Self { order, alias }
    }
}
