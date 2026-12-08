"""Instrument the private natural-curve executable for the sun allocation trial."""

import zipfile

from build import EVIDENCE, compile_shader, replace


def shaders_for_allocation(renderer, shaders):
    # Preserve the checkpoint, age plane and native chain addresses. Two planes
    # hold first observation (one-based) and total individual observations.
    replace(
        renderer / "src/ddgi/tracking.rs", "(1106 + 64 * 5) *", "4 + (1106 + 64 * 7) *"
    )
    domain = shaders / "adgi-domain.glsl"
    replace(domain, "n * 64u * 5u <=", "n * 64u * 7u + 4u <=")
    with domain.open("a", encoding="utf-8") as stream:
        stream.write(
            """
uint budgetControl() { return frameBin(probeCount(), 0u) + 3u * probeCount() * 64u; }
uint spatialUnits(float mass) { return max(1u, uint(round(mass * 2048.))); }
"""
        )
    resolve = shaders / "paper-resolve.comp"
    replace(
        resolve,
        "uint age = state[at];",
        """
      uint plane = probeCount() * 64u;
      if (state[at + plane] == 0u) state[at + plane] = frame.x - 4096u + 1u;
      state[at + 2u * plane] += observations;
      uint age = state[at];""",
    )
    compile_shader(shaders, resolve.name, "paper-resolve.spv", target="vulkan1.1")
    guide = shaders / "paper-guide.comp"
    replace(guide, "void main()", "shared float allocationWeight[8];\nvoid main()")
    replace(
        guide,
        "  state[base + dynamicGuide + o] =",
        """
  uint ctl = budgetControl();
  if (state[ctl + 1u] != 0u) {
    if (state[ctl + 1u] == 2u) state[base + staticGuide + o] = floatBitsToUint(prior);
    allocationWeight[o] = uintBitsToFloat(state[base + staticGuide + o]);
    barrier();
    if (o == 0u) {
      float mass = 0.;
      for (uint i = 0u; i < 8u; ++i) mass += allocationWeight[i];
      if (mass > 0.) atomicAdd(state[ctl + 3u], spatialUnits(mass));
    }
  }
  state[base + dynamicGuide + o] =""",
    )
    compile_shader(
        shaders, guide.name, "z-paper-guide.spv", "-DAXIS=2", target="vulkan1.1"
    )
    # Reuse the archived factorial experiment's sample sequence and quotas.
    with zipfile.ZipFile(EVIDENCE / "ddgi-fp32-allocation-evidence.zip") as archive:
        sampler = (
            archive.read("factorial.comp").decode().split("shared uint ends[8];", 1)[1]
        )
    walk = shaders / "paper-walk.comp"
    replace(walk, "void main()", "void nativeWalk()")
    with walk.open("a", encoding="utf-8") as stream:
        stream.write("\nshared uint ends[8];\n" + sampler)
    replace(
        walk,
        "uint p=gl_WorkGroupID.x",
        "if (state[budgetControl()+1u]==0u) { nativeWalk(); return; }\n  uint p=gl_WorkGroupID.x",
    )
    replace(walk, "ctl=paperChain(probeCount(),laneCount())", "ctl=budgetControl()")
    replace(
        walk,
        "uint mode=state[ctl+1u];",
        "uint mode=2u; // weighted probe count, balanced octants",
    )
    replace(
        renderer / "src/ddgi/adaptive.rs",
        '"paper-walk", 0, 64, true, true',
        '"paper-walk", 0, 64, true, false',
    )


def driver_for_allocation(path):
    replace(
        path, "4 * (384 + (3 + 1106 + 4 + 64 * 5)", "4 * (388 + (3 + 1106 + 4 + 64 * 7)"
    )
    replace(
        path,
        "file.len() + reduce::PROBES as usize * 64 * 4",
        "file.len() + 16 + reduce::PROBES as usize * 64 * 12",
    )
    replace(
        path,
        "    let mut times = String::new();",
        """
    let allocation: u32 = std::env::var("SUN_ALLOCATION")?.parse()?;
    if allocation > 2 { return Err("unknown allocation".into()); }
    let targets = if allocation != 0 { fs::read(folder.join("targets.bin"))? } else { vec![] };
    let mut debt = 0i64;
    let mut goal = 16 * reduce::PROBES as u32;
    let mut times = String::new();""",
    )
    replace(
        path,
        "    for index in first..end {",
        """
    if allocation != 0 && targets.len() != (end-first) as usize * 8 {
        return Err("one native ray count and static count required per frame".into());
    }
    if allocation != 0 {
        goal = u32::from_le_bytes(targets[4..8].try_into()?);
    }
    for index in first..end {""",
    )
    replace(
        path,
        "        let anchor = DdgiCamera",
        """
        let params = [goal, allocation, 0, 0].map(u32::to_le_bytes).concat();
        g.upload_buffer("probe allocation", ids[5], sizes[5]-16, &params)?;
        let anchor = DdgiCamera""",
    )
    replace(
        path,
        """if index == LIGHT_OFF || index + 1 == LIGHT_OFF + 960 {
                let bytes = reduce::PROBES * 64 * 4;
                reads.push((folder.join(format!("age-{index}.bin")), bytes,
                    g.readback_buffer("curve age", ids[5], sizes[5]-bytes, bytes)?));
            }""",
        """
            if matches!(index-LIGHT_OFF+1, 1 | 16 | 60 | 960 | 3600) {
                let plane = reduce::PROBES * 64 * 4;
                reads.push((folder.join(format!("bins-{index}.bin")), 2*plane,
                    g.readback_buffer("direction evidence", ids[5], sizes[5]-16-2*plane, 2*plane)?));
            }
            if index == LIGHT_OFF + 59 {
                for (name, i) in [("atlas", 3), ("uniform", 1)] {
                    reads.push((folder.join(format!("{name}-180.bin")), sizes[i],
                        g.readback_buffer("receiver provenance", ids[i], 0, sizes[i])?));
                }
            }""",
    )
    replace(
        path,
        "            if extended && ((index + 1).is_multiple_of(180)",
        """
            reads.push((folder.join("ray-row"), 28,
                g.readback_buffer("frame ray costs", ids[9], u64::from((index%180)*16+9)*4, 28)?));
            if extended && ((index + 1).is_multiple_of(180)""",
    )
    replace(path, "if flicker || replay { 1 } else { 3 }", "1")
    replace(
        path,
        "                fs::write(path, data)?;",
        """
                if path.ends_with("ray-row") {
                    let mut rays = [0u32; 7];
                    for (slot, bytes) in rays.iter_mut().zip(data.chunks_exact(4)) {
                        *slot = u32::from_le_bytes(bytes.try_into()?);
                    }
                    if allocation != 0 {
                        let row = &targets[(number-first) as usize*8..][..8];
                        let target = i64::from(u32::from_le_bytes(row[..4].try_into()?));
                        let error = target - rays.iter().map(|&n| i64::from(n)).sum::<i64>();
                        debt += error;
                        goal = (f64::from(rays[2]) + (error as f64 + 0.25*debt as f64)/2.4)
                            .round().clamp(0., 1_150_000.) as u32;
                    }
                } else { fs::write(path, data)?; }""",
    )
