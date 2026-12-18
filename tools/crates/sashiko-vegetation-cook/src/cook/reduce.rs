//! Endpoint edge collapses within a single material. Pin split UVs/hard
//! normals, keep chart boundaries on the boundary and never flip a face.
//! Independent one-rings may collapse together in a pass.
use crate::{Mesh, Vec3};
use std::{collections::BTreeMap, sync::Arc};

fn normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a)
}

fn signed_area([[x, y], [u, v], [s, t]]: [[f32; 2]; 3]) -> f32 {
    (u - x) * (t - y) - (s - x) * (v - y)
}

pub(super) fn simplify(source: &Arc<Mesh>, target: usize) -> Arc<Mesh> {
    let vertices = &source.vertices;
    let position = |i: u32| vertices[i as usize].position;
    let uv = |i: u32| vertices[i as usize].uv;
    let mut faces = source.indices.as_chunks::<3>().0.to_vec();
    if faces.len() <= target {
        return source.clone();
    }
    let mut split = vec![false; vertices.len()];
    let mut unique = BTreeMap::new();
    for (i, v) in vertices.iter().enumerate() {
        if let Some(old) = unique.insert(v.position.to_array().map(f32::to_bits), i) {
            split[old] = true;
            split[i] = true;
        }
    }
    let mut links = vec![Vec::new(); vertices.len()];
    let mut pinned = vec![false; vertices.len()];
    let mut boundary = vec![false; vertices.len()];
    let mut redirect = vec![0; vertices.len()];
    while faces.len() > target {
        links.iter_mut().for_each(Vec::clear);
        boundary.fill(false);
        pinned.clone_from_slice(&split);
        let mut edges = BTreeMap::new();
        for (i, &face) in faces.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (face[k], face[(k + 1) % 3]);
                links[a as usize].push(i);
                *edges.entry((a.min(b), a.max(b))).or_insert(0usize) += 1;
            }
        }
        for (&(a, b), &count) in &edges {
            if count == 1 {
                boundary[a as usize] = true;
                boundary[b as usize] = true;
            }
        }
        let mut choices = Vec::with_capacity(edges.len());
        for ((a, b), count) in edges {
            if count > 2 || a == b {
                continue;
            }
            for (from, to) in [(a, b), (b, a)] {
                let index = from as usize;
                if pinned[index] || boundary[index] && count != 1 {
                    continue;
                }
                let incident = &links[index];
                // A detached two-triangle card is a UV rectangle. Collapsing
                // one side cuts its silhouette and texture coverage in half.
                if count == 1 && incident.len() <= 2 && links[to as usize].len() <= 2 {
                    let first = incident[0];
                    let adjacent = faces[first]
                        .iter()
                        .flat_map(|&v| &links[v as usize])
                        .find(|&&face| face != first);
                    if adjacent.is_none_or(|&second| {
                        faces[first]
                            .iter()
                            .chain(&faces[second])
                            .all(|&v| links[v as usize].iter().all(|&f| f == first || f == second))
                    }) {
                        continue;
                    }
                }
                let delta = position(to) - position(from);
                let mut cost = delta.dot(delta) * 0.01;
                let mut legal = true;
                for &i in incident {
                    let face = faces[i];
                    let n = normal(face.map(position)).normalize_or_zero();
                    cost += n.dot(delta).powi(2);
                    if face.contains(&to) {
                        continue;
                    }
                    let moved = face.map(|v| if v == from { to } else { v });
                    let new = normal(moved.map(position)).normalize_or_zero();
                    let t = signed_area(face.map(uv));
                    if n.dot(new) < 0.25 || t != 0. && t * signed_area(moved.map(uv)) <= 0. {
                        legal = false;
                        break;
                    }
                }
                // Do not discard the last triangle of a disconnected spray.
                if legal && (incident.len() > count || links[to as usize].len() > count) {
                    choices.push((cost, from, to, count));
                }
            }
        }
        choices.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
        for (i, v) in redirect.iter_mut().enumerate() {
            *v = i as u32;
        }
        let mut remaining = faces.len();
        for (_, a, b, count) in choices {
            if remaining <= target {
                break;
            }
            if pinned[a as usize] || redirect[b as usize] != b || remaining <= count {
                continue;
            }
            // A neighbouring edit invalidates both the cost and flip test.
            if links[a as usize]
                .iter()
                .any(|&i| faces[i].iter().any(|&v| redirect[v as usize] != v))
            {
                continue;
            }
            redirect[a as usize] = b;
            for &i in &links[a as usize] {
                for v in faces[i] {
                    pinned[v as usize] = true;
                }
            }
            remaining -= count;
        }
        if remaining == faces.len() {
            break;
        }
        faces.retain_mut(|face| {
            *face = face.map(|v| redirect[v as usize]);
            let [a, b, c] = *face;
            a != b && b != c && c != a
        });
    }
    if faces.is_empty() || faces.len() == source.indices.len() / 3 {
        return source.clone();
    }
    let mut result = Mesh::default();
    redirect.fill(u32::MAX);
    for &index in faces.as_flattened() {
        let id = &mut redirect[index as usize];
        if *id == u32::MAX {
            *id = result.vertices.len() as u32;
            result.vertices.push(vertices[index as usize]);
        }
        result.indices.push(*id);
    }
    Arc::new(result)
}
