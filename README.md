<h1 align="center">
  <img src="docs/theme/sashiko.svg" width="360" alt="Sashiko">
</h1>

**Sashiko (刺し子) is a Rust game engine for people and AI agents building games together.**
You can inspect a game at a specific tick, change the code or assets, then replay the same inputs to see what changed.

> [!WARNING]
> **Sashiko is under active development and may change substantially.**
> APIs, file formats, tools, and workflows may change without backward compatibility.
> If you build on Sashiko, pin the commit you use.

[Getting started](docs/guides/getting-started.md) · [Examples](docs/guides/examples.md) · [Documentation](docs/README.md) · [Tested configurations and limitations](docs/verification/current.md)

Most guides and design notes are in Japanese.

## Try it without a GPU

Why is the basement door still closed when the player has the key? Reproduce this in the [door and key example](verification/hosts/inspector-door/src/main.rs) without a window, shaders, or game assets.

Install Git and rustup. The repository [pins the Rust toolchain](rust-toolchain.toml). You also need MSVC and the Windows SDK on Windows, or a C/C++ compiler and linker on Linux. To skip large asset downloads, set `GIT_LFS_SKIP_SMUDGE=1` before cloning.

Run these commands from the repository root.

```sh
cargo sashiko --project verification/hosts/inspector-door doctor --json
cargo sashiko --project verification/hosts/inspector-door run -- --ticks 1
cargo sashiko --project verification/hosts/inspector-door run -- --ticks 2
```

Each run starts a fresh game. Compare the two results.

```jsonl
{"tick":"1","door":"2","open":false,"held_basement_key":true}
{"tick":"2","door":"2","open":true,"held_basement_key":true}
```

On the first tick, the door checks for the key **before** the player picks it up. On the next tick, the same check succeeds.

To see which operations the game exposes to tools and agents, connect to the inspector.

```sh
cargo sashiko --project verification/hosts/inspector-door inspect --json
```

The response lists the available operations. The [live inspector walkthrough](docs/development/inspector.md#live-inspector) shows how to pause when the door denies entry, inspect the key presented at that moment, and step forward one tick.

## Explore the engine

| What to try | Where to start |
| --- | --- |
| Walk through a Japanese hillside village | [Terrain Walk](docs/guides/terrain-runtime.md) loads a prepared landscape on Windows. Follow the [valley route](verification/scenes/terrain/README.md#satoyama-valley) across the wooden bridge or edit the terrain in [Terrain Lab](docs/guides/terrain-lab.md). |
| Experiment with physics | In [Physics Lab](verification/scenes/physics/README.md#physics-lab) on Windows, click the center and then the corner of a box to compare how it spins. |
| Inspect a rendered frame | Start with the [small frame scene](docs/guides/examples.md#frame-scene) on Vulkan or Direct3D 12. [Replay a capture](docs/guides/visual-qa.md) to compare pixels or [profile the frame](docs/guides/profiling.md) to investigate a slowdown. |
| Explore a larger scene | Open Bistro or Sponza in the [scene viewer](verification/scenes/renderer/docs/viewer.md). Check [Bistro's Git LFS requirements and asset licenses](verification/scenes/renderer/assets/bistro/README.md) before downloading. |

### The Rainbound Hart (雨を曳く鹿)

In this [playable Windows prototype](examples/rainbound-hart/README.md), you follow water-filled hoofprints from a hillside village to a white stag. Dodge its charge and shoot the black arrows caught in its antlers to bring rain back to the valley.

The game uses the full Satoyama Valley with temporary character models and procedural animation. Both D3D12 and Vulkan require hardware ray queries for [dynamic indirect lighting](docs/design/rainbound-hart.md#谷の間接光). Follow the [setup guide](examples/rainbound-hart/README.md#ソースから起動する) to build the valley and the AgX display LUT. Pass the resulting `valley/player` directory to `--assets`.

```powershell
cargo sashiko --project examples/rainbound-hart run --assets $assets
```

Append `-- --trek` to watch the hunter cross the upper footbridge, climb to the saddle and return to the village after the hunt. The [third-person walk guide](examples/rainbound-hart/README.md#三人称で岩峰まで往復する) explains how to save frames and camera positions.

## Work with the source

Use [`cargo sashiko`](docs/guides/projects.md) for game projects and [`cargo xtask`](docs/development/tooling.md#repository-tasks) for repository maintenance.

| Command | What it lists |
| --- | --- |
| `cargo sashiko list` | Sample projects and the operations each supports |
| `cargo sashiko list --verification` | Focused test scenes and hosts |
| `cargo xtask list` | Build, generation, and verification tasks |

- **Runtime** — Start with the [game API](crates/sashiko/src/lib.rs). The [runtime crates](crates/) cover fixed updates, input and replay, animation, physics, audio, terrain, and world streaming.
- **Rendering** — The [render graph](docs/design/rendergraph-overview.md) describes passes and resource dependencies. The [rendering guide](docs/design/renderer-pipelines.md) covers custom pipelines and the standard PBR renderer.
- **Tools and tests** — [Authoring tools](tools/) and [verification scenes](verification/README.md) live separately from the runtime. See the [workspace layout](docs/development/repository.md#crate-boundaries) for dependency boundaries.

Before contributing, read the [development workflow](docs/development/workflow.md) and [Beads setup](.beads/README.md). Choose [checks that cover your change](docs/development/testing.md#verification-scope).

## Logo

Open the [animated logo](docs/theme/sashiko-intro.svg) in a browser to watch the stitches form. The 2.8-second animation ends on black. Reload to replay it. With reduced motion enabled, the [finished logo](docs/theme/sashiko.svg) stays visible.

Windows apps can [opt in to the startup screen](docs/design/game-engine.md#startup). The runtime and the 1080p60 movie share the renderer and sound effect. The SVG is silent. To export the movie, install NumPy and PyAV with libx264 and AAC support, then run `python -B tools/sashiko-intro/prepare.py --movie sashiko-intro.mp4` from the checkout.

## License

Sashiko is licensed under the [Apache License 2.0](LICENSE). Check the license and attribution notes that accompany each third-party asset, including [Bistro](verification/scenes/renderer/assets/bistro/README.md).
