"""Build the six bounded frame-gain curves against the common alpha checkpoints."""

from build import replace

UPDATES = 96
EVENT = 4096
TRACK = 16 * 60
HOLD = 10 * 60


def configure_shaders(renderer, shaders, *, natural=False):
    # Preserve the complete checkpoint, including the old RGBA frame scratch.
    # Append a separate age plane, initialized to zero exactly once on restore.
    replace(renderer / "src/ddgi/tracking.rs", "1106 + 64 * 4", "1106 + 64 * 5")
    replace(
        shaders / "adgi-domain.glsl",
        "n * 64u * 4u <= uint(state.length())",
        "n * 64u * 5u <= uint(state.length())",
    )
    resolve = shaders / "paper-resolve.comp"
    if not natural:
        replace(
            resolve, "if (!paperReady()", f"if (frame.x >= {EVENT+TRACK}u || !paperReady()"
        )
    replace(
        resolve,
        "float alpha = state[light] == 0u ? 1. : 1. / float(state[183]);",
        f"""
      uint at = frameBin(probeCount(), 0u) + 64u * p + i;
      uint age = state[at];
      float u = float(age) / {UPDATES}.;
      float scale = 1. - u;
      if (state[184] == 1u) scale *= scale;
      if (state[184] == 3u) scale = 1. - u * u;
      float alpha = state[light] == 0u ? 1. : scale / float(state[183]);
      state[at] = min(age + 1u, {UPDATES}u);""",
    )


def configure_driver(path, *, natural=False):
    replace(path, "3 + 1106 + 4 + 64 * 4", "3 + 1106 + 4 + 64 * 5")
    replace(
        path,
        "file.len() + reduce::PROBES as usize * 64 * 16",
        "file.len() + reduce::PROBES as usize * 64 * 4",
    )
    replace(
        path,
        "if let Some(s) = &decay {\n        s.initialize",
        """let curve: u32 = std::env::var("STATIC180_CURVE")?.parse()?;
    if !alpha_step || !(1..=3).contains(&curve) {
        return Err("expected a light step and a curve in 1..=3".into());
    }
    init[5][184 * 4..185 * 4].copy_from_slice(&curve.to_le_bytes());
    if let Some(s) = &decay {
        s.initialize""",
    )
    replace(
        path,
        '"alpha-off" | "alpha-on" => LIGHT_OFF + 60',
        f'"alpha-off" | "alpha-on" => LIGHT_OFF + {3600 if natural else TRACK+HOLD}',
    )
    replace(
        path,
        "if audit_frame_bins && index == 180 {",
        f"""
            if index == LIGHT_OFF || index + 1 == LIGHT_OFF + {TRACK} {{
                let bytes = reduce::PROBES * 64 * 4;
                reads.push((folder.join(format!("age-{{index}}.bin")), bytes,
                    g.readback_buffer("curve age", ids[5], sizes[5]-bytes, bytes)?));
            }}
            if audit_frame_bins && index == 180 {{""",
    )
