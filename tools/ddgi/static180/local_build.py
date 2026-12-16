"""Private local-response fixture. All edits target the generated capture workspace."""

import shutil

from build import HERE, replace


def configure_shaders(renderer, shaders):
    replace(
        renderer / "src/ddgi/kernels.rs",
        "32 * u64::from(triangles)",
        "32 * u64::from(triangles) + 80",
    )
    paper = shaders / "adgi-pass.glsl"
    replace(
        paper,
        '#include "panel.glsl"',
        """
// Same two-sided horizontal quads as the raster mesh, in world metres.
int boardHit(vec3 pos, vec3 dir, float eps, inout float limit) {
  vec4 g = scene[scene.length()-1];
  if (abs(dir.y) < 1e-8) return -1;
  float t = (g.y-pos.y)/dir.y;
  vec3 hit = pos+t*dir;
  if (!(t > eps && t < limit) || abs(hit.x-g.x) > .78) return -1;
  int idx = abs(hit.z-g.z)<=.55 ? 0 : (g.w<9999. && abs(hit.z-g.w)<=.55 ? 1 : -1);
  if (idx < 0) return -1;
  limit = t;
  return (scene.length()-5)/2 + idx;
}
#include "panel.glsl" """,
    )
    replace(
        shaders / "panel.glsl",
        "rayQueryEXT q;",
        "float closest = limit;\n    if (boardHit(start,d,eps,closest)>=0) return false;\n    rayQueryEXT q;",
    )
    replace(
        paper,
        "  return tri;",
        "  int board = boardHit(pos,d,epsilon,t);\n  return board>=0 ? board : tri;",
    )
    replace(
        shaders / "paper-pilot.comp",
        "  if (!paperReady()",
        """
  if (p == 0u && i < 3u && paperReady()) {
    // Shoot independent vertical test rays at A, the midpoint and B.
    vec4 g = scene[scene.length()-1];
    float mid = uintBitsToFloat(state[188]);
    float t;
    int hit = paperIntersect(p,vec3(g.x,g.y+.2,mid+float(i)-1.),vec3(0,-1,0),t);
    int first = (scene.length()-5)/2;
    state[192u+i] = hit>=first && abs(t-.2)<.0001 ? uint(hit-first+1) : 0u;
  }
  if (!paperReady()""",
    )
    resolve = shaders / "paper-resolve.comp"
    replace(
        resolve,
        "    if (observations != 0u) {",
        """
    uint at = frameBin(probeCount(), 0u) + 64u*p+i;
    uint last = state[at];
    bool warm = state[183] == 192u;
    uint oct = octantOf(texelDirection(i,8u));
    bool changed = uintBitsToFloat(state[base+dynamicGuide+oct]) > 0.;
    bool rising = changed && (last & 128u)==0u;
    uint age = warm ? 96u : (rising ? 0u : last & 127u);
    if (!warm && rising) {
      vec3 center = gridPosition(p);
      vec3 site = uintBitsToFloat(uvec3(state[186],state[187],state[188]));
      if (all(lessThanEqual(abs(center-site),vec3(2.,2.5,2.5))))
        atomicMin(state[195], frame.x);
    }
    state[at] = age | (changed ? 128u : 0u);
    if (observations != 0u) {""",
    )
    replace(
        resolve,
        """uint at = frameBin(probeCount(), 0u) + 64u * p + i;
      uint age = state[at];""",
        "// Per-direction age is rearmed only by the native locally filtered change signal.",
    )
    replace(
        resolve,
        "scale / float(state[183]);",
        "(warm ? 1. : scale) / float(state[183]);",
    )
    replace(
        resolve,
        "state[at] = min(age + 1u, 96u);",
        "state[at] = min(age+1u,96u) | (changed ? 128u : 0u);",
    )


def configure_driver(driver):
    # Limit access to the unuploaded scene to the experiment's private copy.
    asset = driver.parent / "crates/sashiko-asset/src/scene"
    load = asset / "display/load.rs"
    load.with_suffix("").mkdir(exist_ok=True)
    shutil.copyfile(HERE / "local_boards.rs", load.with_suffix("") / "local_boards.rs")
    replace(load, "impl SceneLoad {", "pub mod local_boards;\n\nimpl SceneLoad {")
    replace(load, ".checked_add(spare)", ".checked_add(spare + 3)")
    replace(
        asset / "display.rs",
        "pub use load::SceneLoad;",
        "pub use load::{SceneLoad, local_boards::Boards};",
    )
    replace(
        asset.with_suffix(".rs"),
        "pub use display::{DisplayScene, SceneLoad, SceneShaders};",
        "pub use display::{Boards, DisplayScene, SceneLoad, SceneShaders};",
    )
    path = driver / "src/main.rs"
    replace(path, "let triangles: Vec", "let mut triangles: Vec")
    replace(
        path,
        'let world = fs::read(out.join("world.bin"))?;',
        """
    let boards = sashiko_asset::scene::Boards::new()?;
    let lights = [boards.light()?];
    let mut world = fs::read(out.join("world.bin"))?;
    boards.extend_world(&mut triangles,&mut world);""",
    )
    replace(
        path,
        "let view = load.camera();",
        "boards.prepare(&mut load)?;\n    let view = load.camera();",
    )
    replace(
        path,
        "setup.prepare(load.assets())",
        "setup.prepare(load.assets().with_lights(&lights))",
    )
    replace(
        path,
        "let mut input = display.input();",
        """
        let shape = boards.position(&mut display,index)?;
        g.upload_buffer("board geometry",ids[0],sizes[0]-16,&shape)?;
        let mut input = display.input().with_lights(&lights);""",
    )
    replace(path, "if !alpha_step ||", "if !(alpha_prepare || alpha_step) ||")
    replace(
        path,
        "init[5][184 * 4..185 * 4]",
        """
    for (word, v) in init[5][186*4..189*4].chunks_exact_mut(4).zip(boards.center()) {
        word.copy_from_slice(&v.to_le_bytes());
    }
    if alpha_prepare {
        let bytes = reduce::PROBES as usize * 64 * 4;
        let start = init[5].len() - bytes;
        for word in init[5][start..].chunks_exact_mut(4) {
            word.copy_from_slice(&96u32.to_le_bytes());
        }
    }
    init[5][195*4..196*4].copy_from_slice(&u32::MAX.to_le_bytes());
    init[5][184 * 4..185 * 4]""",
    )
    replace(
        path,
        '"alpha-off" | "alpha-on" => LIGHT_OFF + 3600',
        '"alpha-off" | "alpha-on" => LIGHT_OFF + std::env::var("BOARD_FRAMES")?.parse::<u32>()?',
    )
    replace(
        path,
        "if index == LIGHT_OFF || index + 1 == LIGHT_OFF + 960 {",
        """
            if alpha_step && (index == LIGHT_OFF || index==LIGHT_OFF+60 ||
                index==LIGHT_OFF+120 || index+1==end) {
                reads.push((folder.join(format!("witness-{index}.bin")),16,
                    g.readback_buffer("probe witness",ids[5],192*4,16)?));
            }
            if index == LIGHT_OFF || index + 1 == LIGHT_OFF + 960 {""",
    )
