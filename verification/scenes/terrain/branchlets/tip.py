"""Read the original cedar needles for a fixed, reproducible camera study."""
import numpy as np

# Six vertices per awl, matching vegetation's cooked/woodland/branch/needles.rs.
INDICES = [0, 1, 3, 0, 3, 2, 1, 4, 3, 2, 3, 5, 3, 4, 5]
BUDGET = 96


def needles(tree, count):
    """Convert the archived growing points to the shader's three float4s."""
    axes = []
    for _ in range(count):
        tree.read(6, "f")  # stem endpoints
        n, = tree.read()
        data = np.fromfile(tree.file, "<f4", n * 12).reshape(n, 12)
        params = data[:, [0, 1, 2, 9, 3, 4, 5, 10, 6, 7, 8, 11]]
        params[:, 11] = data[:, 11].view("<u4")
        axes.append(np.ascontiguousarray(params))
    return axes


def specimen(src, doc, form, axes):
    """Use Studio's actual geometry for both mesh paths; exclude the rachis."""
    primitive, = doc["meshes"][1 + form]["primitives"]
    acc = doc["accessors"][primitive["attributes"]["POSITION"]]
    view = doc["bufferViews"][acc["bufferView"]]
    blob = src / doc["buffers"][view["buffer"]]["uri"]
    assert view["byteStride"] == 48 and acc.get("byteOffset", 0) == 0
    vertices = np.fromfile(blob, "<f4", acc["count"] * 12,
                           offset=view["byteOffset"]).reshape(-1, 12)
    idx = doc["accessors"][primitive["indices"]]
    iv = doc["bufferViews"][idx["bufferView"]]
    assert iv["buffer"] == view["buffer"] and primitive.get("mode", 4) == 4
    dtype = {5123: "<u2", 5125: "<u4"}[idx["componentType"]]
    indices = np.fromfile(blob, dtype, idx["count"],
                          offset=iv["byteOffset"] + idx.get("byteOffset", 0))
    offset = start = 0
    kept = []
    for params in axes:
        offset += 8  # four sides of the rachis, two triangles on each
        start += 24
        end = start + len(params) * len(INDICES)
        expected = offset + np.arange(len(params))[:, None] * 6 + INDICES
        np.testing.assert_array_equal(indices[start:end], expected.ravel())
        start = end
        n = len(params) * 6
        strip = vertices[offset:offset+n]
        assert len(strip) == n
        # The opposite base vertices straddle an authored crease. Check
        # the tip, which lies on the control axis, without rebuilding it.
        np.testing.assert_allclose(strip[5::6, :3], params[:, :3] + params[:, 4:7],
                                   rtol=1e-5, atol=1e-6)
        kept.append(strip)
        offset += n
    assert offset == len(vertices) and start == len(indices)
    return np.vstack(kept)


def cluster(groups, height):
    """Select complete shoots near the lit edge, preserving all relative poses."""
    target = np.array([0., .73, .20]) * height
    centers = []
    for poses, _, vertices in groups:
        center = vertices[:, :3].mean(axis=0)
        centers.append(poses[:, :, :3] @ center + poses[:, :, 3])
    distances = np.linalg.norm(np.vstack(centers) - target, axis=1)
    chosen = np.zeros(len(distances), dtype=bool)
    chosen[np.argsort(distances, kind="stable")[:BUDGET]] = True
    subset = []
    begin = 0
    for poses, controls, vertices in groups:
        active = poses[chosen[begin:begin + len(poses)]]
        begin += len(poses)
        if len(active):
            subset.append((active, controls, vertices))

    # The reference is the master glTF transformed into the same world
    # frame. The other paths perform these transforms on the GPU.
    def unit(v):
        return v / np.linalg.norm(v, axis=1, keepdims=True)

    expanded = []
    for poses, _, vertices in subset:
        for frame in poses:
            basis = frame[:, :3]
            mesh = vertices.copy()
            mesh[:, :3] = vertices[:, :3] @ basis.T + frame[:, 3]
            normal = unit(vertices[:, 3:6] @ np.linalg.inv(basis))
            tangent = vertices[:, 8:11] @ basis.T
            mesh[:, 3:6] = normal
            mesh[:, 8:11] = unit(tangent - normal * (tangent * normal).sum(axis=1, keepdims=True))
            expanded.append(mesh)

    reference = np.vstack(expanded)
    lo = reference[:, :3].min(axis=0)
    hi = reference[:, :3].max(axis=0)
    span = (hi - lo).max()
    origin = (lo + hi) * .5
    origin[1] -= span * .5
    # Apply the same translation before transforming the local vertices
    # on both CPU and GPU. Avoid losing precision to large scene offsets.
    i = 0
    for poses, _, vertices in subset:
        poses[:, :, 3] -= origin
        for frame in poses:
            reference[i:i + len(vertices), :3] = vertices[:, :3] @ frame[:, :3].T + frame[:, 3]
            i += len(vertices)
    print(f"sample span {span:.6f} m, distance {span*1.50:.6f} and {span*.61:.6f} m")
    return subset, reference, span
