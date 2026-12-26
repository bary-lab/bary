//! `bary` — 3.7 MiB AI-Native GPU Cinema Path-Tracer, Industrial CAD Engine & Slim MCP Server.
//! Zero desktop GUI (`egui`/`winit`) overhead, Lazy GPU initialization (~15 ms CAD/eval cold start),
//! and < 1,000-token Slim MCP by default for Claude Code, Cursor, Codex, and headless pipelines.

fn main() {
    bary_mcp::cli::run_cli(bary_mcp::cli::CliBrand {
        bin_name: "bary",
        tagline: "AI-Native GPU Cinema 3D/CAD Engine & Slim MCP Server",
        gpu_capable: true,
        neural_denoiser_default: false,
    });
}
