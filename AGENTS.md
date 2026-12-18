# Sashiko

## Scope and completion

- Questions, reviews and monitoring alone are read-only. Investigate and
  report failures. Fix them only within an authorized implementation task.
  Explicit user limits take precedence.
- A request to implement or edit includes relevant checks, documentation and
  Beads updates, commit, integration into `main`, push to `origin/main` and CI
  verification. Resolve in-scope failures and report any remaining blockers.
- Default to `main`. Fetch and fast-forward before editing. Preserve local
  changes and keep unrelated work out of the commit.
- Track changes in [Beads](.beads/README.md). Start issue work with `bd prime`
  once per session. Inspect the relevant issue, create it if missing and claim
  it before editing. Record dependencies and progress there, then close it on
  completion and [reclaim its outputs](docs/development/workflow.md#task-outputs).
  Use `bd ready` when choosing work. Sync Dolt separately before
  and after work.

## Parallel edits

- Only one integrator may change or push `main`. Use a dedicated
  `<main-checkout>/.worktrees/<name>/` on `codex/<task>` per parallel writer.
  Workers validate and commit locally. Read-only work can share a checkout.
- Use the main checkout's Beads DB across worktrees. The integrator combines
  changes on a clean base, checks the combined result, pushes, confirms CI
  and handles issue closure and Dolt sync. Remove only task-owned worktrees
  and branches with no uncommitted or unmerged work after integration and push.

## Waiting for CI and long-running jobs

Check the existing job first. Match Actions by repository, workflow, commit
and run ID. Avoid duplicate runs. Use `clock.sleep` between checks in the
same turn when available. Only when unavailable, use
[sashiko-job-wakeup](.agents/skills/sashiko-job-wakeup/SKILL.md) for one
notification and end the turn when only waiting remains. Verify the actual
result and continue the task.

## Engineering decisions

- Choose the appropriate API and update consumers and docs together.
  Backward compatibility requires an explicit policy decision.
- Use `foo.rs` and `foo/bar.rs`, including tests. Keep `clippy::mod_module_files`
  denied. See [crate boundaries](docs/development/repository.md#crate-boundaries)
  and [test placement](docs/development/testing.md#testing-policy).
- Select [checks by impact](docs/development/testing.md#verification-scope).
  Prefer focused tests or [small scenes](verification/README.md) for engine
  changes. Use the sample game when its content or integration matters.
  Preserve required real-GPU acceptance. Before changing CI or a script it
  runs, establish a baseline and follow the [CI timing policy](docs/development/ci.md#ci-performance).

Apply the relevant sections for each affected area, including during review.

- **Vulkan, Graph lowering and resource lifetime** — follow the
  [current design](docs/design/vulkan.md) and [Vulkan guidance](docs/development/vulkan-best-practices.md#application-rules).
  API, synchronization, lifetime and safety contracts always apply.
- **Adding, moving, disabling or reviewing validation** — follow the
  [validation policy](docs/development/validation-policy.md) and its [acceptance criteria](docs/development/validation-policy.md#verification).
  Preserve safe Rust and native guarantees. Keep repeated checks of guaranteed
  inputs and development diagnostics out of shipping draw and submit paths.
- **Memory** — follow [per-operation guarantees and change budgets](docs/design/memory.md).
  Require zero heap operations within prepared steady-state capacity through
  reclamation, plus [zero renderer resource churn](docs/design/implementation-policy.md#steady-state-memory).
  Bound live replacements and retries. Only required changes may overrun
  time targets. Separate measured results from goals.

## Documents and outputs

- Update the relevant [design or guide](docs/README.md). Keep current evidence
  in the [verification topic](docs/verification/current.md) and superseded
  material in Git history. Maintain the index, [book](docs/SUMMARY.md) and links.
- Only workers on the same issue share the main checkout's temporary
  `task-runs/<beads-id>/`. Never depend on another issue's outputs, including
  a parent's. Recreate inputs from pinned sources and recipes on a cache miss.
  Use [`cargo sashiko`](docs/guides/projects.md) for project operations and
  [`cargo xtask`](docs/development/tooling.md#repository-tasks) for checkout tasks.
  Keep production tools in `tools/`, project recipes with their projects,
  cross-crate acceptance in `verification/` and third-party installs in `.tools/`.
- Reuse the checkout's Cargo `target/`. Isolate builds only when required
  under `target/isolated/<beads-id>/` in the main checkout or in the task's
  own worktree. Release large intermediates after their last use.
- Record conclusions, key measurements and reproduction steps. Keep generated
  evidence out of Git and LFS by default. Follow [retention exceptions](docs/development/workflow.md#verification-retention).
  Deliver requested files outside scratch before closure. The integrator
  [removes this issue's scratch and isolated builds](docs/development/workflow.md#task-outputs)
  after jobs and readers finish. Record blocked cleanup and resume it at last use.
