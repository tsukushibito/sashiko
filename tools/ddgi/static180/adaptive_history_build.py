"""Configure the paired fixed/adaptive private capture and its local-light fixture."""

from build import HERE, replace


def configure_history(renderer, driver, trace, blend, *, ea_bins=0, hold_define=None):
    rust = renderer / "src/ddgi.rs"
    main = driver / "src/main.rs"
    stride = 5 if hold_define and hold_define != "EA_HOLD" else 4
    if hold_define == "EA_NORMALIZATION":
        stride = 6
    elif hold_define == "EA_HISTORY_CAUSE":
        stride = 11
    words = stride * ea_bins if ea_bins else 3  # vec4 records per probe
    replace(rust, "counts: &[u8])", "counts: &[u8], adaptive: bool)")
    replace(
        rust,
        "u32::from(count).to_le_bytes()",
        "(u32::from(count) | (u32::from(adaptive) << 8)).to_le_bytes()",
    )
    # Only the experimental blend may access this extra plane. The
    # prepared binding also supplies the range for Graph recording.
    kernels = renderer / "src/ddgi/kernels.rs"
    replace(kernels, "kernel.import(self)?", "kernel.import(self, pass)?")
    replace(
        kernels,
        "fn import(&self, profile: &Profile<'_>)",
        "fn import(&self, profile: &Profile<'_>, pass: DdgiPass)",
    )
    replace(
        kernels,
        "min_size: profile.bytes(source),",
        "min_size: if pass == DdgiPass::Integrate && matches!(source, Source::Atlas) {"
        f" profile.atlas + profile.atlas / 321 * {words} "
        "} else { profile.bytes(source) },",
    )
    replace(
        main, "tracking.atlas_bytes(),", f"tracking.atlas_bytes() + PROBES as u64 * {16 * words},"
    )
    replace(
        main,
        "if data.len() != init[i].len() {",
        """if i == 3 && data.len() == tracking.atlas_bytes() as usize {
                init[i][..data.len()].copy_from_slice(&data);
                continue;
            }
            if data.len() != init[i].len() {""",
    )
    replace(
        main,
        "ddgi.set_experiment_counts(&quotas);",
        "ddgi.set_experiment_counts(&quotas, flags & 256 != 0);",
    )
    replace(
        main,
        "let mut quotas =",
        """let spot = [pbr::LocalLight::Spot(pbr::SpotLight::new(
        pbr::PointLight::from_candela([-8.5, 2.1, -4.], 9., [1., 0.6, 0.3], 1800.)?,
        [1., 0.2, 0.], 0.23, 0.48,
    )?)];
    let mut quotas =""",
    )
    # The receiver measures indirect only. Supply the emitter to DDGI without
    # changing the prepared Forward light list or drawing a direct component.
    replace(
        main,
        "ddgi.update_camera(",
        """let mut lighting_input = display.input();
            lighting_input.sun = input.sun;
            if flags & 512 != 0 {
                lighting_input.sun = display.input().sun;
                if flags & 1 == 0 { lighting_input.lights = &spot; }
            }
            ddgi.update_camera(""",
    )
    replace(main, "[0.; 3], input),", "[0.; 3], lighting_input),")
    for shader in (trace, blend):
        replace(
            shader,
            "min(plan[2u * slots + probe],",
            "min(plan[2u * slots + probe] & 255u,",
        )
    replace(
        blend,
        "uint(atlas.length()) / probeStride",
        f"uint(atlas.length()) / (probeStride + {words}u)",
    )
    if ea_bins:
        from ea_history_build import configure_estimator

        configure_estimator(blend, ea_bins, hold_define=hold_define, stride=stride)
        if hold_define in ("EA_PERSISTENT_AUDIT", "EA_NORMALIZATION", "EA_HISTORY_CAUSE"):
            replace(main, "let ticket = frame.submit()?;", """let history_size = sizes[3] - tracking.atlas_bytes();
        let history = if flags & 1024 != 0 {
            Some(g.readback_buffer("directional history", ids[3], tracking.atlas_bytes(), history_size)?)
        } else { None };
        let ticket = frame.submit()?;""")
            replace(main, "output.flush()?;", """if let Some(token) = history {
            data.resize(history_size as usize, 0);
            done.readback_into(token, &mut data)?;
            output.write_all(&data)?;
        }
        output.flush()?;""")
            replace(main, "let mode = if flags & 8 != 0 {", "let mode = if flags & 8 != 0 && flags & 2048 == 0 {")
        return
    replace(
        blend,
        "float classify(",
        (HERE / "adaptive_history.glsl").read_text() + "\nfloat classify(",
    )
    replace(
        blend,
        "    float maxDistance",
        """    if (bin == 0u) estimateGain(probe, slots, first, end, lit);
    barrier();
    float maxDistance""",
    )
    replace(
        blend,
        "                    if (maximum(-delta)",
        """                    if ((plan[2u * slots + probe] & 256u) != 0u && keep > 0.)
                        keep = 1. - observationGain;
                    if (maximum(-delta)""",
    )
