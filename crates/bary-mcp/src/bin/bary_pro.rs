//! `bary-pro` — Cinema Pro Tier (< 100 MiB self-contained bundle with Intel OIDN 2.x Neural Denoiser).
//! Combines Bary's Metal/Vulkan/DX12 WGSL Compute Path Tracer, ReSTIR DI, Sky 2D CDF, and Blender 5.3.1
//! calibrated AgX with Apache-2.0 Intel OpenImageDenoise 2.x auxiliary-AOV neural denoising.

fn main() {
    bary_mcp::cli::run_cli(bary_mcp::cli::CliBrand {
        bin_name: "bary-pro",
        tagline: "AI-Native Cinema Pro 3D Engine (ReSTIR DI + Intel OIDN 2.x Neural Denoiser)",
        gpu_capable: true,
        neural_denoiser_default: true,
    });
}
