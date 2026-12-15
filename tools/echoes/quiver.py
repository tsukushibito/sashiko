"""Cook three LODs of the pinned quiver_tree_01 scan, preserving its texture charts."""

import numpy as np


# Triangle budgets for trunk and crown combined are 10,000 / 4,800 / 1,600.
TARGETS = {"trunk": (4000, 1600, 530), "crown": (6000, 3200, 1070)}


def name(part, level):
    return f"quiver-{level}-{part}"


MESHES = tuple(name(part, level) for part, targets in TARGETS.items() for level in range(len(targets)))


def _cross(p):
    return np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0])


def _quadrics(p, triangles):
    """Accumulate incident plane errors, damping the influence of large faces."""
    tri = p[triangles]
    normals = _cross(tri)
    area = np.linalg.norm(normals, axis=1)
    normals /= np.maximum(area[:, None], 1.e-20)
    plane = np.column_stack((normals, -np.sum(normals * tri[:, 0], axis=1)))
    q = np.einsum("ij,ik,i->ijk", plane, plane, np.sqrt(area))
    matrices = np.zeros((len(p), 4, 4))
    for corner in triangles.T:
        np.add.at(matrices, corner, q)
    return matrices


def _edges(faces, weld, n):
    """Associate directed chart edges (u, v) with geometric edges (a, b)."""
    m = len(weld)
    i, j = faces.ravel(), np.roll(faces, 1, axis=1).ravel()
    u, v = divmod(np.unique(np.concatenate((i*m + j, j*m + i))), m)
    keys, edge, count = np.unique(weld[u]*n + weld[v], return_inverse=True, return_counts=True)
    edge = edge.ravel()
    a, b = divmod(keys, n)

    # Keep a separate endpoint for every UV split at a. A seam can absorb
    # an interior point, but not the other way round.
    copies = np.bincount(weld[np.unique(u)], minlength=n)
    valid = count == copies[a]
    ambiguous = (edge[1:] == edge[:-1]) & (u[1:] == u[:-1])
    valid[edge[1:][ambiguous]] = False
    return a, b, valid, u, v, edge


def _independent(a, b, score, n):
    """Move at most one corner per triangle. Prefer the lower index on ties."""
    cheapest = np.full(n, np.inf)
    np.minimum.at(cheapest, a, score)
    winner = np.flatnonzero(np.isfinite(score) & (score == cheapest[a]))
    winner = winner[np.unique(a[winner], return_index=True)[1]]
    lower = (cheapest[b] < cheapest[a]) | ((cheapest[b] == cheapest[a]) & (a > b))
    active = np.ones(n, dtype=bool)
    active[a[lower]] = False
    return winner[active[a[winner]]]


def _flips(p, before, a, b):
    """Find sources that invert a surviving face or flatten it to a line."""
    mapping = np.arange(len(p), dtype=np.int64)
    mapping[a] = b
    after = mapping[before]
    keep = np.all(after != np.roll(after, 1, axis=1), axis=1)
    changed = keep & np.any(after != before, axis=1)
    old, new = _cross(p[before[changed]]), _cross(p[after[changed]])
    denied = before[changed][np.sum(old * new, axis=1) <= 0.]
    return denied[denied != mapping[denied]]


def _remap(faces, weld, n, edges, selected, far):
    a, b, _, u, v, edge = edges
    remap = np.arange(len(weld), dtype=np.int64)
    if far:
        # The smallest level cannot reach its budget with all seams locked.
        # Only unmatched copies fall back to an active chart at the endpoint.
        representative = np.zeros(n, dtype=np.int64)
        np.maximum.at(representative, weld[u], u)
        dest = np.arange(n, dtype=np.int64)
        dest[a[selected]] = b[selected]
        moving = dest[weld] != weld
        remap[moving] = representative[dest[weld[moving]]]
    moved = np.zeros(len(a), dtype=bool)
    moved[selected] = True
    mask = moved[edge]
    src, dst = u[mask], v[mask]
    # Chart edges are sorted by (u, v). A split far endpoint may offer
    # multiple copies. Pick one deterministically instead of scatter races.
    last = np.r_[src[1:] != src[:-1], True]
    remap[src[last]] = dst[last]
    faces = remap[faces]
    tri = weld[faces]
    return faces[np.all(tri != np.roll(tri, 1, axis=1), axis=1)]


def levels(vertices, indices, part):
    """Collapse to existing endpoints so retained corners keep authored normals and UVs."""
    p, weld = np.unique(vertices[:, :3].astype(np.float64), axis=0, return_inverse=True)
    # Packed directed-edge keys can exceed 32 bits, including on Windows.
    weld = weld.ravel().astype(np.int64)
    n = len(p)
    faces = indices.reshape(-1, 3).astype(np.int64)
    q = _quadrics(p, weld[faces])
    blocked = np.empty(0, dtype=np.int64)
    for level, target in enumerate(TARGETS[part]):
        far = level == 2
        while len(faces) > target:
            edges = _edges(faces, weld, n)
            a, b, valid = edges[:3]
            y = np.column_stack((p[b], np.ones(len(b))))
            score = np.einsum("ij,ijk,ik->i", y, q[a], y)
            score += 1.e-5 * np.sum((p[a] - p[b])**2, axis=1)
            if not far:
                score[~valid] = np.inf
            score[np.isin(a*n + b, blocked, assume_unique=True)] = np.inf
            selected = _independent(a, b, score, n)
            if not len(selected):
                raise ValueError(f"cannot reduce {part} to {target} triangles")
            denied = _flips(p, weld[faces], a[selected], b[selected])
            if len(denied):
                rejected = np.isin(a[selected], denied)
                bad = selected[rejected]
                blocked = np.union1d(blocked, a[bad]*n + b[bad])
                selected = selected[~rejected]
                if not len(selected):
                    continue
            # Recompute the neighbourhood after the cheapest 40% of moves.
            count = min((len(faces) - target + 1) // 2, int(len(selected) * .4) + 1)
            if len(selected) > count:
                selected = selected[np.argsort(score[selected])[:count]]
            np.add.at(q, b[selected], q[a[selected]])
            faces = _remap(faces, weld, n, edges, selected, far)
        used, compact = np.unique(faces, return_inverse=True)
        yield name(part, level), vertices[used], compact.ravel()
