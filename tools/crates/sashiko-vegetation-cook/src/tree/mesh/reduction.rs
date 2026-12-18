//! Build a connected drawing skeleton without changing growth, collision or shoot IDs.
use super::{Canopy, TRIANGLE_BUDGETS, bole, cards::Cluster, collar, sides};
use crate::{
    Error,
    tree::{Bud, Segment, TreeSkeleton},
};

pub(super) struct Topology {
    terminal: Vec<bool>,
    continues: Vec<Option<usize>>,
    fork: Vec<bool>,
    priority: Vec<usize>,
    pub canopy: Canopy,
}

impl Topology {
    pub fn new(tree: &TreeSkeleton) -> Self {
        let n = tree.segments.len();
        let mut terminal = vec![true; n];
        let mut continues = vec![None; n];
        let mut fork = vec![false; n];
        let mut reach = vec![0f32; n];
        let mut score = vec![0f32; n];
        // Preserve long leaders as well as thick wood. An ancestor always
        // outranks its descendants, including on a taper with equal radii.
        for (i, s) in tree.segments.iter().enumerate().rev() {
            reach[i] += (s.tip - tree.start(s)).length();
            score[i] = score[i].max(reach[i] * s.radius.sqrt());
            if let Some(p) = s.parent {
                terminal[p] = false;
                if s.order == tree.segments[p].order {
                    continues[p] = Some(i);
                } else {
                    fork[p] = true;
                }
                reach[p] = reach[p].max(reach[i]);
                score[p] = score[p].max(score[i]);
            }
        }
        let mut order = (0..n)
            .filter(|&i| tree.segments[i].order != 0)
            .collect::<Vec<_>>();
        order.sort_unstable_by(|&a, &b| score[b].total_cmp(&score[a]).then(a.cmp(&b)));
        let canopy = Canopy::fit(tree, &terminal);
        Self {
            terminal,
            continues,
            fork,
            priority: order,
            canopy,
        }
    }

    fn keep_ring(&self, tree: &TreeSkeleton, i: usize, lod: usize) -> bool {
        let s = &tree.segments[i];
        let (Some(parent), Some(next)) = (s.parent, self.continues[i]) else {
            return true;
        };
        let p = &tree.segments[parent];
        if self.fork[i] || s.order != p.order || s.year.is_multiple_of([2, 3, 4][lod]) {
            return true;
        }
        // Drop only short, nearly straight runs. Keep a bend when the
        // original centre would fall outside the replacement branch.
        let chord = tree.segments[next].tip - p.tip;
        let offset = s.tip - p.tip;
        offset.cross(chord).length() > chord.length() * s.radius * [0.75, 1.5, 3.][lod]
    }

    pub fn fit(&self, source: &TreeSkeleton, lod: usize) -> Result<Plan, Error> {
        let mut keep = vec![false; source.segments.len()];
        let mut remaining = TRIANGLE_BUDGETS[lod];
        for (i, s) in source.segments.iter().enumerate() {
            if s.order == 0 && self.keep_ring(source, i, lod) {
                remaining = remaining
                    .checked_sub(
                        cost(source, s, lod) + bole::stubs(source, s, lod) * branch_cost(lod, 1),
                    )
                    .ok_or(Error::Capacity("trunk triangles"))?;
                keep[i] = true;
            }
        }
        // Allocate slightly more to the distant canopy. Small trees
        // return unused foliage triangles to the wood. A singleton retained
        // on its original tip has no extra support to pay for.
        let foliage = if lod == 2 {
            remaining * 3 / 4
        } else {
            remaining * 7 / 10
        };
        let clusters = groups(source, self, lod, foliage);
        let mut single = vec![false; keep.len()];
        for c in &clusters {
            remaining -= c.budget(lod);
            single[c.source] = c.single;
        }
        for &i in &self.priority {
            let s = &source.segments[i];
            if s.order > 3 - lod as u8 || !self.keep_ring(source, i, lod) {
                continue;
            }
            let need = cost(source, s, lod) - if single[i] { Cluster::SUPPORT } else { 0 };
            if need > remaining {
                break;
            }
            keep[i] = true;
            remaining -= need;
        }
        Ok(simplify(source, &keep, clusters))
    }
}

// A continuation adds exactly one ring. Pay for the end cap once, when
// starting the branch, even if more rings are added later.
fn cost(tree: &TreeSkeleton, s: &Segment, lod: usize) -> usize {
    if s.parent.is_some_and(|p| tree.segments[p].order == s.order) {
        return 2 * sides(lod, s.order) as usize;
    }
    branch_cost(lod, s.order)
}

pub(super) fn branch_cost(lod: usize, order: u8) -> usize {
    let n = sides(lod, order) as usize;
    let base = if collar(lod, order) { 2 * n } else { 0 };
    let cap = if order == 0 { n } else { n - 2 };
    base + 2 * n + cap
}

pub(super) struct Plan {
    pub tree: TreeSkeleton,
    pub retained: Vec<usize>,
    pub child: Vec<Option<usize>>,
    pub clusters: Vec<Cluster>,
}

// Keep canopy subdivision independent from the number of rings used for wood.
// Group nearby shoots along the widest axis. Each group stays attached through
// one real shoot and the nearest surviving ancestor of that shoot.
fn groups(tree: &TreeSkeleton, topology: &Topology, lod: usize, budget: usize) -> Vec<Cluster> {
    let mut tips: Vec<_> = tree
        .segments
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            (topology.terminal[i] && (s.bud != Bud::Dead || lod == 0)).then_some(i)
        })
        .collect();
    let mut limit = tips.len().min(budget / 6);
    while limit > 0 {
        let mut out = Vec::with_capacity(limit);
        split(tree, &mut tips, limit, &mut out);
        let cost = out.iter().map(|c| c.budget(lod)).sum::<usize>();
        if cost <= budget {
            return out;
        }
        // The overshoot ensures the integer limit decreases strictly.
        limit = limit * budget / cost;
    }
    Vec::new()
}

fn split(tree: &TreeSkeleton, tips: &mut [usize], count: usize, out: &mut Vec<Cluster>) {
    let point = |i: usize| tree.segments[i].tip;
    if count == tips.len() {
        out.extend(tips.chunks(1).map(|t| Cluster::from_tips(tree, t)));
        return;
    }
    if count > 1 {
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for &i in tips.iter() {
            for (j, x) in point(i).to_array().into_iter().enumerate() {
                low[j] = low[j].min(x);
                high[j] = high[j].max(x);
            }
        }
        let axis = (0..3)
            .max_by(|&a, &b| (high[a] - low[a]).total_cmp(&(high[b] - low[b])))
            .unwrap();
        let n = count / 2;
        let mid = tips.len() * n / count;
        tips.select_nth_unstable_by(mid, |&a, &b| {
            point(a).to_array()[axis]
                .total_cmp(&point(b).to_array()[axis])
                .then(a.cmp(&b))
        });
        let (a, b) = tips.split_at_mut(mid);
        split(tree, a, n, out);
        split(tree, b, count - n, out);
        return;
    }
    tips.sort_unstable();
    out.push(Cluster::from_tips(tree, tips));
}

pub(super) fn simplify(source: &TreeSkeleton, keep: &[bool], clusters: Vec<Cluster>) -> Plan {
    let segments = &source.segments;
    let mut reduced = Vec::with_capacity(keep.iter().filter(|&&v| v).count());
    let mut retained = Vec::with_capacity(segments.len());
    for (i, &s) in segments.iter().enumerate() {
        let parent = s.parent.map(|p| retained[p]);
        let attachment = if keep[i] {
            let index = reduced.len();
            reduced.push(Segment { parent, ..s });
            index
        } else {
            parent.expect("the root is always retained")
        };
        retained.push(attachment);
    }
    let segments = &reduced;
    let mut child = vec![None; segments.len()];
    for (i, s) in segments.iter().enumerate() {
        if let Some(p) = s.parent
            && s.order == segments[p].order
        {
            child[p] = Some(i);
        }
    }
    Plan {
        tree: TreeSkeleton {
            segments: reduced.into(),
            config: source.config,
            species: source.species.clone(),
        },
        retained,
        child,
        clusters,
    }
}
