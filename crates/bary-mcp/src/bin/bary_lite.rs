//! `bary-lite` — 2.2 MiB Zero-GPU Pure-Rust Headless 3D/CAD Engine & Slim MCP Server.
//! Zero `wgpu`, zero `egui`, zero `tokio`, zero GPU drivers required: runs in any Linux container,
//! CI runner, SSH server, or Mac/Windows terminal.

fn main() {
    bary_mcp::cli::run_cli(bary_mcp::cli::CliBrand {
        bin_name: "bary-lite",
        tagline: "Zero-GPU Pure-Rust 3D/CAD Engine & Slim MCP Server",
        gpu_capable: false,
    });
}
