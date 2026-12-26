//! `bary-lite` — 865 KiB Sub-1MB Zero-GPU Pure-Rust Headless 3D/CAD Engine, CPU Path Tracer & Slim MCP Server.
//! Zero `wgpu`, zero `egui`, zero `tokio`, zero GPU drivers required: runs in any Linux container,
//! CI runner, SSH server, or Mac/Windows terminal.

fn main() {
    bary_mcp::cli::run_cli(bary_mcp::cli::CliBrand {
        bin_name: "bary-lite",
        tagline: "Sub-1MB Zero-GPU Pure-Rust 3D/CAD Engine & CPU Path Tracer",
        gpu_capable: false,
        neural_denoiser_default: false,
    });
}
