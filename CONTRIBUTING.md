# Contributing to Bary Studio

Thank you for contributing to **Bary Studio**! We welcome bug reports, performance improvements, geometry/rendering enhancements, MCP tools, documentation fixes, and interoperability tests with [`bary`](https://github.com/bary-lab/bary).

---

## Prerequisites

- **Rust Toolchain**: Rust `1.85+` (Edition `2024`) via `rustup`
- **GPU Drivers**: Metal (macOS), Vulkan (Linux/Windows), or DirectX 12 (Windows) for `bary-render` tests
- **Python 3.10+** *(optional)*: for running MCP example scripts in `examples/`

---

## Workspace Architecture Rules

Before opening a PR, ensure your changes preserve our **8-crate acyclic dependency boundary** (see [`ARCHITECTURE.md`](./ARCHITECTURE.md)):

```text
bary-math -> bary-geo -> bary-scene -> bary-command -> bary-io -> bary-render -> bary-mcp -> bary-app
```

1. **No circular or upward dependencies**: e.g., `bary-scene` and `bary-command` must never depend on `bary-io`, `bary-render`, or `bary-mcp`.
2. **Headless-first core**: `bary-math`, `bary-geo`, `bary-scene`, `bary-command`, and `bary-io` must compile and pass all tests without a GPU or windowing context.
3. **Single Command Bus**: Any state-mutating UI action or MCP tool must execute through `bary_command::CommandEngine` so it participates in atomic batch rollback, bounded Undo/Redo history, and command logging.
4. **Safety Invariants**:
   - All hierarchy reparenting must go through `Scene::set_parent` (cycle & existence checks).
   - All transforms must pass `Transform::validate()` (no `NaN`/`Inf` values or zero-length quaternions).
   - All `bary.scene.v1` exports must maintain exact camelCase parity with `bary` and deterministic key/ID ordering (`BTreeMap` + sorted vectors).

---

## Development & Verification Checklist

Run the full verification suite locally before submitting a pull request:

```bash
# 1. Compile all crates, examples, and test targets
cargo check --workspace --all-targets

# 2. Run all unit & integration tests across the 8 crates
cargo test --workspace

# 3. Verify zero Clippy warnings
cargo clippy --workspace --all-targets
```

---

## Pull Request Guidelines

- Keep PRs focused and logically scoped (e.g., `feat(bary-io): ...`, `fix(bary-scene): ...`, `docs: ...`).
- Add unit or integration tests for every new command, MCP tool, geometry operator, or bug fix.
- If modifying `BarySceneIR` (`crates/bary-io/src/bary_ir.rs`), document the schema impact and verify round-trip determinism (`export -> JSON -> import -> export` byte equality).
- Update `CHANGELOG.md` under the appropriate release section for user-visible changes.

---

## Licensing & Contributor Agreement

By submitting a contribution to Open-Core crates (`bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-mcp`), you agree that your contribution is licensed under the repository's dual **MIT OR Apache-2.0** license (see [`LICENSE`](./LICENSE)). Contributions to dual-licensed Layer-2 components (`bary-render`, `bary-app`) follow the governance policy documented in [`ARCHITECTURE.md`](./ARCHITECTURE.md) and [`LICENSE-COMMERCIAL.md`](./LICENSE-COMMERCIAL.md).
