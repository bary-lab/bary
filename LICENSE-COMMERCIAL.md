# Bary Studio Commercial & OEM License

Copyright (c) 2026 Bary Lab / Bary Studio Contributors. All rights reserved.

## Dual-Licensing Overview

Bary Studio uses a **Three-Layer Open-Core & Dual-License** model (see [`ARCHITECTURE.md`](./ARCHITECTURE.md)):

1. **Open-Core Engine & Standards (`bary-math`, `bary-geo`, `bary-scene`, `bary-command`, `bary-io`, `bary-mcp`)**:
   - Permanently licensed under permissive **MIT OR Apache-2.0** terms (see [`LICENSE`](./LICENSE)).
   - Includes the canonical `bary.scene.v1` interchange specification and Bary Web HTML exporter.
2. **Bary Studio Workbench & Cinema Renderer (`bary-render`, `bary-app`) + Pro Extensions**:
   - Available under open-source community terms, with an **AGPLv3 / Commercial Dual-License** path for hosted network services and derivative SaaS platforms, plus optional **Commercial / OEM Licensing** under this document.

---

## When You Need a Commercial License

A Commercial or OEM License from Bary Lab is recommended or required if your organization wishes to:

- Embed or white-label **Bary Studio** (`bary-app` / `bary-render`) inside a proprietary desktop, cloud, or SaaS product without copyleft source-disclosure obligations.
- Deploy **Pro / Enterprise Layer-3 extensions**, including:
  - Distributed **Cloud Render Farm** `ViewportBackend` clusters
  - Vertical Industry Asset & Material Packs (ArchViz, Automotive, Packaging, Robotics)
  - **Enterprise MCP Governance** (SSO/OIDC auth, RBAC tool policies, compliance audit sinks)
- Obtain commercial warranties, IP indemnification, priority bug fixes, custom shader/format engineering, or dedicated SLA support.

---

## Licensing Tiers

| Tier | Target Organization | Includes |
| :--- | :--- | :--- |
| **Community / Open-Core** | Individual creators, OSS projects, academic research | Full Open-Core crates, local workbench, `bary.scene.v1` IR, community issue tracker |
| **Studio Pro** | Design agencies, AI 3D startups, game/VFX teams | Commercial redistribution rights, vertical asset/material packs, priority support |
| **Enterprise / OEM** | Cloud platforms, CAD/DCC vendors, large enterprises | White-label OEM rights, Cloud Render Farm `ViewportBackend`, SSO/RBAC MCP middleware, SLA & IP indemnity |

---

## Contact

For commercial licensing, OEM agreements, or enterprise evaluations:

- **Organization**: Bary Lab (`https://github.com/bary-lab/bary-studio`)
- **Email**: `licensing@bary-lab.dev`
- **Security Issues**: See [`SECURITY.md`](./SECURITY.md)

*Note: This document summarizes Bary Studio's commercial licensing framework and does not by itself grant commercial rights without a mutually executed license agreement with Bary Lab.*
