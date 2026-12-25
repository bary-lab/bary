# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `0.2.x` | Yes |
| `< 0.2.0` | No — please upgrade to `0.2.0+` |

---

## Security & Hardening Architecture

Bary Studio is built to run both interactively on local workstations and autonomously under AI Agent control via the Model Context Protocol (MCP). The following safeguards are enforced by default:

1. **Localhost-Only MCP Binding**:
   - The embedded desktop MCP Streamable HTTP server binds exclusively to `127.0.0.1` (loopback) by default. Do **not** expose the unauthenticated HTTP MCP endpoint directly to public networks without an Enterprise Layer-3 auth proxy (TLS + OIDC/JWT + RBAC).
2. **Anti-DoS Graph & Numeric Guards**:
   - **Hierarchy Cycle Guard**: `Scene::set_parent` rejects self-parenting and multi-node cycles (`A -> B -> ... -> A`), and world-transform evaluation breaks corrupted cycles safely using visited-set tracking.
   - **Transform Finite/NaN Guard**: Non-finite (`NaN`/`Inf`) coordinates, scales, and zero-length quaternions are rejected at the command bus and `BarySceneIR` import boundary.
   - **Bounded Undo Memory Cap**: `CommandEngine` caps Undo/Redo history depth (`DEFAULT_MAX_HISTORY_DEPTH = 200`, configurable via `set_max_history_depth`) to prevent unbounded RAM exhaustion during long-running agent loops.
3. **HTML / Script Injection Defense**:
   - `export_scene_to_bary_web_html` escapes HTML titles and escapes `</` sequences inside embedded `<script type="application/json">` `bary.scene.v1` payloads, preventing script-breakout XSS from untrusted scene or entity names.
   - Exported HTML pages contain zero third-party CDN links or external script loads.
4. **Untrusted Asset Parsing**:
   - `.glb`/`.gltf`, `.obj`, `.usda`, and `.bary.json` importers validate schema versions, array bounds, indices, and transform finiteness prior to committing scene state.

---

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Instead, report them confidentially:
- **Email**: `security@bary-lab.dev`
- **GitHub**: Use **GitHub Private Vulnerability Reporting** under the Security tab of `bary-lab/bary-studio`.

Please include:
- A clear description of the vulnerability and affected crate(s) / MCP tool(s)
- Minimal reproduction steps or sample `.bary.json` / `.glb` / JSON-RPC payload
- Potential impact and any suggested remediation

### Response Timeline
- **Acknowledgement**: Within 48 hours
- **Triage & Severity Assessment**: Within 5 business days
- **Fix & Coordinated Disclosure**: Prioritized based on severity, with credit given to reporters unless anonymity is requested
