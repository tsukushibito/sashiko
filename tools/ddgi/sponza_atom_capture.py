"""Run inside the O3DE Editor via --runpython with SPONZA_ATOM_OUTPUT set."""

import json
import os
from pathlib import Path
import traceback

import azlmbr.atom as atom
import azlmbr.bus as bus
import azlmbr.components as components
import azlmbr.entity as entity
import azlmbr.legacy.general as general
import azlmbr.math as azmath
import azlmbr.editor as editor

OUT = Path(os.environ["SPONZA_ATOM_OUTPUT"])
FIXTURE = json.loads((OUT.parent / "fixture/fixture.json").read_bytes())


def named(name):
    filt = entity.SearchFilter()
    filt.names = [name]
    (found,) = entity.SearchBus(bus.Broadcast, "SearchEntities", filt)
    return found


def capture(path, name, slot):
    # A hierarchy identifies the main viewport even when the Editor also runs a preview.
    result = atom.FrameCaptureRequestBus(
        bus.Broadcast,
        "CapturePassAttachment",
        str(path),
        ["MainPipeline_0", name],
        slot,
        1,
    )
    return result is not None and result.IsSuccess()


def measure():
    if any(OUT.glob("gi-*.dds")):
        raise ValueError("Use an empty capture directory for each run")
    general.idle_enable(True)
    if not general.open_level_no_prompt("SponzaDDGI"):
        raise RuntimeError("Unable to open the measurement level")
    general.set_viewport_expansion_policy("FixedSize")
    general.set_viewport_size(576, 444)
    general.idle_wait_frames(30)
    panel, grid, camera = named("Panel0"), named("Grid"), named("MeasurementCamera")
    editor.EditorCameraRequestBus(bus.Broadcast, "SetViewFromEntityPerspective", camera)
    with (OUT / "capture.log").open("w", buffering=1) as log:

        def component(op, *args):
            return editor.EditorComponentAPIBus(bus.Broadcast, op, *args)

        (kind,) = component("FindComponentTypeIdsByEntityType", ["Light"], 0)
        light = component("GetComponentOfType", panel, kind).GetValue()
        print(
            "viewport",
            general.get_viewport_size(),
            "light enabled",
            component("IsComponentEnabled", light),
            file=log,
        )
        for label, owner in [
            ("Light", panel),
            ("Quad Shape", panel),
            ("Diffuse Probe Grid", grid),
            ("Box Shape", grid),
        ]:
            types = component("FindComponentTypeIdsByEntityType", [label], 0)
            if types:
                obj = component("GetComponentOfType", owner, types[0])
                if obj.IsSuccess():
                    for key in component("BuildComponentPropertyList", obj.GetValue()):
                        if any(
                            n in key.lower()
                            for n in (
                                "intensity",
                                "width",
                                "height",
                                "spacing",
                                "dimensions",
                                "update",
                                "rays per probe",
                                "color",
                                "scrolling",
                            )
                        ):
                            val = component("GetComponentProperty", obj.GetValue(), key)
                            print(
                                label,
                                key,
                                (
                                    str(val.GetValue())
                                    if val.IsSuccess()
                                    else "unavailable"
                                ),
                                file=log,
                            )

        def pose(t):
            def lerp(key):
                a, b = (v[key] for v in FIXTURE["views"])
                x, y, z = [(1 - t) * l + t * r for l, r in zip(a, b)]
                return x, -z, y

            p = lerp("position")
            tm = azmath.Transform_CreateLookAt(
                azmath.Vector3(*p), azmath.Vector3(*lerp("target")), 2
            )
            components.TransformBus(bus.Event, "SetWorldTM", camera, tm)
            components.TransformBus(
                bus.Event, "SetWorldTranslation", grid, azmath.Vector3(*p)
            )

        pose(0)
        for frame in range(2700):
            if 120 <= frame <= 179:
                pose((frame - 119) / 60)
            if frame == 1500:
                second = component(
                    "GetComponentOfType", named("Panel1"), kind
                ).GetValue()
                if not component("DisableComponents", [second]):
                    raise RuntimeError("black control failed")
            if frame == 300:
                if not component("DisableComponents", [light]) or component(
                    "IsComponentEnabled", light
                ):
                    raise RuntimeError("light-off failed")
                print("Panel0 disabled", file=log)
            if (
                frame in FIXTURE["captures"]
                or (300 <= frame <= 420 and frame % 3 == 0)
                or frame in (450, 480, 510, 899, 1499, 1739, 2699)
                or (420 < frame < 1499 and frame % 12 == 0)
                or (272 <= frame < 300 and frame % 3 == 0)
            ):
                ok = capture(
                    OUT / f"gi-{frame}.dds", "DiffuseProbeGridRenderPass", "Output"
                )
                print("capture", frame, ok, file=log)
            if frame in (119, 299, 539):
                print(
                    "depth",
                    frame,
                    capture(
                        OUT / f"depth-{frame}.dds", "DepthToLinearDepthPass", "Output"
                    ),
                    file=log,
                )
                atom.FrameCaptureRequestBus(
                    bus.Broadcast, "CaptureScreenshot", str(OUT / f"color-{frame}.dds")
                )
            if (
                45 <= frame <= 115 or 120 <= frame <= 179 or 210 <= frame <= 295
            ) and frame % 4 == 0:
                atom.ProfilingCaptureRequestBus(
                    bus.Broadcast,
                    "CapturePassTimestamp",
                    str(OUT / f"time-{frame}.json"),
                )
                atom.ProfilingCaptureRequestBus(
                    bus.Broadcast, "CaptureCpuFrameTime", str(OUT / f"cpu-{frame}.json")
                )
            # Render the requested frame before changing its light or camera.
            general.idle_wait_frames(1)
        general.idle_wait_frames(15)


try:
    measure()
except BaseException:
    (OUT / "capture-error.txt").write_text(traceback.format_exc())
finally:
    general.exit_no_prompt()
