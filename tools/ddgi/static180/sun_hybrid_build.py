"""Build the private variable-ray variant of the standard tracked DDGI trace and blend."""

import shutil

from build import HERE, compile_shader, replace


def configure(renderer, driver, *, unclamped=False, adaptive_history=False, ea_bins=0, hold_define=None):
    # copytree preserves the repository timestamp. The last receiver build in
    # this target directory used a different registry under the same path.
    (renderer / "src/shader_assets/digests.json").touch()
    shaders = renderer / "shaders/ddgi"
    tracking = renderer / "src/ddgi/tracking.rs"
    replace(
        tracking, "self.probes() + self.updates()", "2 * self.probes() + self.updates()"
    )
    replace(
        renderer / "src/ddgi.rs",
        "    pub fn update_camera(",
        """
    pub fn set_experiment_counts(&mut self, counts: &[u8]) {
        assert_eq!(counts.len(), self.tracking.unwrap().probes() as usize);
        let offset = self.upload.len() - counts.len();
        for (word, &count) in self.upload[offset..].iter_mut().zip(counts) {
            *word = u32::from(count).to_le_bytes();
        }
    }

    pub fn update_camera(""",
    )
    trace = shaders / "trace.comp"
    replace(
        trace,
        "vec3 direction(uint index, bool fixedRay) {",
        """shared float surfaceWeight[32];
vec3 direction(uint index, bool fixedRay, uint lightingCount) {""",
    )
    replace(
        trace,
        "fixedRayCount : raysPerProbe - fixedRayCount",
        "fixedRayCount : lightingCount",
    )
    replace(
        trace,
        "    float solidAngleWeight",
        """    uint lightingCount = min(plan[2u * slots + probe], raysPerProbe - fixedRayCount);
    if (!fixedRay && rayIndex - fixedRayCount >= lightingCount)
        return;
    float solidAngleWeight""",
    )
    replace(
        trace, "direction(rayIndex, true)", "direction(rayIndex, true, lightingCount)"
    )
    replace(
        trace,
        "direction(rayIndex - fixedRayCount, false)",
        "direction(rayIndex - fixedRayCount, false, lightingCount)",
    )
    replace(
        trace,
        "        rays[id] = Ray(vec4(d, t)",
        """        surfaceWeight[rayIndex] = exp(-2. * abs(distance) / length(stepM.xyz));
        rays[id] = Ray(vec4(d, t)""",
    )
    replace(
        trace,
        "        traceSample(i);",
        """        traceSample(i);
    barrier();
    if (gl_LocalInvocationID.x == 0u) {
        uint slots = uint(atlas.length()) / probeStride;
        uint p = plan[slots + gl_WorkGroupID.x];
        float weight = 0.;
        for (uint i = 0u; i < fixedRayCount; ++i) weight += surfaceWeight[i];
        rayMetrics[uint(rayMetrics.length()) - 8u * (slots - p) + 7u] =
            floatBitsToUint(weight / float(fixedRayCount));
    }""",
    )
    blend = shaders / "blend.comp"
    if unclamped:
        replace(
            blend,
            "                    if (dot(delta, vec3(.2126, .7152, .0722)) > 0.1)\n"
            "                        delta *= 0.25;\n",
            "",
        )
    replace(
        blend,
        "const uint first = fixedRayCount, end = raysPerProbe;",
        "uint first = fixedRayCount, end = first + min(plan[2u * slots + probe], raysPerProbe - first);",
    )
    replace(
        blend,
        "                vec3 sampleValue =",
        "                if (weightSum == 0.) continue;\n                vec3 sampleValue =",
    )
    shutil.copyfile(HERE / "sun_hybrid.rs", driver / "src/main.rs")
    if adaptive_history:
        from adaptive_history_build import configure_history

        if ea_bins:
            configure_history(renderer, driver, trace, blend, ea_bins=ea_bins, hold_define=hold_define)
        else:
            configure_history(renderer, driver, trace, blend)
    compile_shader(
        shaders,
        trace.name,
        "tracked-metrics-trace.spv",
        "-DTRACKED",
        "-DDDGI_METRICS=1",
    )
    compile_shader(
        shaders, blend.name, "tracked-blend.spv", "-DTRACKED", target="vulkan1.1"
    )
