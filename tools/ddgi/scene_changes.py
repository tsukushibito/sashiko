"""World-space placement, changing emitter geometry and independent-light controls."""
import os
import shutil
import subprocess

import numpy as np


def check_scenes(root, binary, seed, validation, room):
    source = root / "lucy-room"
    offset = np.array([11, 5, -7], dtype="<f4")

    def run(directory, points, normals, triangles, world, counts, lights, distance=4):
        directory.mkdir(exist_ok=True)
        np.asarray(triangles + offset, dtype="<f4").tofile(directory / "triangles.bin")
        world.tofile(directory / "world.bin")
        bounds = np.array([[-1, 0, -1], [1, 2, 1]]) + offset
        (directory / "volume.txt").write_text(" ".join(map(str, [*bounds.ravel(), *counts, distance])))
        rows = np.zeros(((len(points)+63)//64*64, 2, 4), dtype="<f4")
        rows[:len(points), 0, :3] = points + offset
        rows[:len(points), 1, :3] = normals
        rows.tofile(directory / "receivers.bin")
        (directory / "patch-count.txt").write_text(str(len(points)))
        with (directory / "lights.txt").open("w") as stream:
            for sky, panels in lights:
                values = list(sky)
                for panel in panels:
                    shifted = panel.copy()
                    shifted[0] += offset
                    values.extend(shifted.ravel())
                print(*values, file=stream)
        env = os.environ.copy()
        if validation:
            shutil.copyfile(source / "vk_layer_settings.txt", directory / "vk_layer_settings.txt")
            env["VK_LAYER_SETTINGS_PATH"] = str(directory)
        subprocess.run([binary, directory, str(seed)], check=True, env=env)
        return np.fromfile(directory / "patches.bin", "<f4").reshape(240, len(points), 2, 4)[..., :3]

    count = int((source / "patch-count.txt").read_text())
    records = np.fromfile(source / "receivers.bin", "<f4").reshape(-1, 2, 4)[:count]
    triangles = np.fromfile(source / "triangles.bin", "<f4").reshape(-1, 3, 3)
    world = np.fromfile(source / "world.bin", "<f4").reshape(-1, 2, 4)
    snapshots = [np.fromstring(line, sep=" ") for line in (source / "lights.txt").read_text().splitlines()]
    moved = run(root / "translated-lucy", records[:, 0, :3], records[:, 1, :3],
                triangles, world, [8]*3, [(s[:3], s[3:].reshape(-1, 4, 3)) for s in snapshots])
    original = np.fromfile(source / "patches.bin", "<f4").reshape(240, count, 2, 4)[..., :3]
    direct_delta = float(abs(moved[:, :, 1] - original[:, :, 1]).max())
    indirect_delta = float(abs(moved[80:120, :, 0].mean(0) - original[80:120, :, 0].mean(0)).max())
    if direct_delta > 0.001 or indirect_delta > 0.003:
        raise ValueError(f"translated Lucy direct/steady indirect delta {direct_delta}, {indirect_delta}")

    # Keep just the planar room shell. Use a non-cubic grid and three floor receivers.
    shell = np.concatenate([np.full(len(m["triangles"]), len(m["triangles"]) == 2)
                           for m in room["meshes"] if not any(m["emission"])])
    pts = np.array([[-0.45, 0, 0], [0.45, 0, 0], [0, 0, 0]])
    normals = np.tile([0, 1, 0], (len(pts), 1))
    blue = np.array([[0.45, 1.8, 0], [0.15, 0, 0], [0, 0, 0.15], [0, 0, 8.]])
    red = blue.copy()
    red[0, 0], red[3] = -0.45, [8, 0, 0]
    green = red.copy()
    green[3] = [0, 8, 0]
    off = red.copy()
    off[3] = 0
    blocker = off.copy()
    blocker[0] = [0.45, 0.9, 0]
    schedule = ([red]*40 + [green]*40 + [off]*40 + [blocker]*20 + [None]*100)
    def small(name, schedule):
        return run(root / name, pts, normals, triangles[shell], world[shell], [5, 6, 7],
                   [(np.zeros(3), [blue] if panel is None else [blue, panel]) for panel in schedule], distance=3.5)
    active = small("two-panels", schedule)
    control = small("blue-only", [None]*240)
    direct = active[:, :, 1]
    if not (direct[0, 0, 0] > direct[0, 1, 0] > 0 and direct[0, 1, 2] > direct[0, 0, 2] > 0):
        raise ValueError("expected independent red and blue lobes")
    np.testing.assert_array_equal(direct[40, :, 1], direct[0, :, 0])
    np.testing.assert_array_equal(direct[40, :, 0], 0)
    np.testing.assert_array_equal(direct[80, :, :2], 0)
    np.testing.assert_array_equal(direct[80, :, 2], direct[0, :, 2])
    np.testing.assert_array_equal(direct[120, 1, 2], 0)
    np.testing.assert_array_equal(direct[140:], control[140:, :, 1])
    if active[39, :, 0, 0].max() <= 0.001 or active[79, :, 0, 1].max() <= 0.001:
        raise ValueError("indirect lighting did not follow the colored emitters")
    residual = float(abs(active[-8:, :, 0]-control[-8:, :, 0]).max())
    if residual > 0.001:
        raise ValueError(f"removed emitter history persists: {residual}")
    return dict(translation_m=offset.tolist(), direct_max_delta=direct_delta,
                indirect_steady_max_delta=indirect_delta, two_light_grid=[5,6,7],
                blue_direct_before=float(direct[119,1,2]), blue_direct_occluded=float(direct[120,1,2]),
                blue_direct_restored=float(direct[140,1,2]), final_indirect_max_delta=residual)
