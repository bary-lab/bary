mod app;
mod node_editor;
mod theme;
mod timeline_panel;
mod workbench;

use app::{DesktopLaunchConfig, BaryDesktopApp};
use clap::{Parser, Subcommand};
use bary_command::CommandEngine;
use bary_mcp::{GpuViewportBackend, McpDispatcher, SharedEngine, serve_http, serve_stdio};
use bary_render::{
    GpuContext, GpuPathTracer, OffscreenRenderRequest, PathTraceConfig, BaryRenderer, ShadingMode,
};
use std::io::{BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Parser, Debug)]
#[command(
    name = "bary-studio",
    version,
    about = "Bary Studio — High-Performance AI-Native 3D Creation Engine & Workbench"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Embedded Live MCP HTTP port when launching desktop workbench
    #[arg(long, default_value_t = 3721)]
    mcp_port: u16,

    /// Optional `.barys` project file to open on launch
    #[arg(long)]
    project: Option<String>,

    /// Window width in logical points
    #[arg(long, default_value_t = 1440)]
    width: u32,

    /// Window height in logical points
    #[arg(long, default_value_t = 900)]
    height: u32,

    /// Start with gentle turntable orbit enabled
    #[arg(long, default_value_t = false)]
    auto_orbit: bool,

    /// Optional directory to record lossless full-workbench frames (Metal UI + 3D Viewport composite)
    #[arg(long)]
    record_dir: Option<String>,

    /// Target capture FPS when --record-dir is set
    #[arg(long, default_value_t = 24)]
    record_fps: u32,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run Bary Studio as an MCP Server (headless stdio, headless HTTP, or stdio bridge to a live desktop workbench)
    Mcp {
        /// Serve JSON-RPC 2.0 MCP over stdin/stdout (default)
        #[arg(long, default_value_t = true)]
        stdio: bool,

        /// Serve MCP over Streamable HTTP instead of stdio (e.g. 127.0.0.1:3721)
        #[arg(long)]
        http: Option<SocketAddr>,

        /// Forward stdio MCP calls into a running Bary Studio Desktop Workbench (e.g. 127.0.0.1:3721)
        #[arg(long)]
        connect: Option<String>,

        /// Optional `.barys` project file to preload
        #[arg(long)]
        project: Option<String>,

        /// Expose full 78-tool fine-grained MCP catalog instead of default 5-tool Slim mode (< 1,000 tokens)
        #[arg(long, default_value_t = false)]
        full_tools: bool,
    },
    /// Render a scene headlessly on the native GPU and save a PNG
    Render {
        /// Optional `.barys` project file (defaults to Studio scene if omitted)
        #[arg(long)]
        project: Option<String>,

        /// Output PNG path
        #[arg(short, long)]
        output: String,

        #[arg(long, default_value_t = 1280)]
        width: u32,

        #[arg(long, default_value_t = 720)]
        height: u32,

        /// Shading mode: pbr, wireframe, normals, depth, entity_id, unlit
        #[arg(long, default_value = "pbr")]
        shading: String,

        /// Output 2x2 quad-view contact sheet (Perspective / Front / Right / Top)
        #[arg(long, default_value_t = false)]
        quad_view: bool,
    },
    /// Render with Bary Studio's Cycles-class GPU Compute Path Tracer + À-Trous Denoiser
    Pathtrace {
        #[arg(long)]
        project: Option<String>,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value_t = 960)]
        width: u32,
        #[arg(long, default_value_t = 600)]
        height: u32,
        #[arg(long, default_value_t = 64)]
        samples: u32,
        #[arg(long, default_value_t = 5)]
        bounces: u32,
        #[arg(long, default_value_t = true)]
        denoise: bool,
    },
    /// Execute a Bary-Pipe declarative 3D/CAD/Cinema script (inline or from `-f file.bary`)
    Run {
        /// Inline Bary-Pipe script string
        script: Option<String>,
        /// Read Bary-Pipe script from a file
        #[arg(short, long)]
        file: Option<String>,
        /// Optional `.barys` project to preload
        #[arg(long)]
        project: Option<String>,
    },
}

fn main() -> anyhow::Result<()> {
    // Log to stderr so `mcp --stdio` stdout stays 100% pure JSON-RPC
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        None => {
            let mcp_addr: SocketAddr = ([127, 0, 0, 1], cli.mcp_port).into();
            BaryDesktopApp::run(DesktopLaunchConfig {
                title: format!("Bary Studio — AI-Native 3D Engine (MCP :{})", cli.mcp_port),
                width: cli.width,
                height: cli.height,
                mcp_addr,
                project_path: cli.project,
                auto_orbit: cli.auto_orbit,
                record_dir: cli.record_dir,
                record_fps: cli.record_fps,
            })?;
        }
        Some(Commands::Mcp {
            stdio: _,
            http,
            connect,
            project,
            full_tools,
        }) => {
            if let Some(target) = connect {
                run_stdio_to_http_bridge(&target)?;
                return Ok(());
            }

            let mut engine = CommandEngine::studio_default();
            if let Some(ref p) = project {
                engine.load_project(p, bary_command::CommandSource::System)?;
            }
            let backend = GpuViewportBackend::new_headless()
                .map_err(|e| anyhow::anyhow!("GPU init failed: {e}"))?;
            let shared = SharedEngine::new(
                Arc::new(Mutex::new(engine)),
                Arc::new(backend),
                None,
            );
            let profile = if full_tools {
                bary_mcp::McpToolProfile::Full
            } else {
                bary_mcp::McpToolProfile::Slim
            };
            let dispatcher = McpDispatcher::with_profile(shared, profile);

            if let Some(addr) = http {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()?;
                rt.block_on(serve_http(dispatcher, addr))?;
            } else {
                serve_stdio(dispatcher)?;
            }
        }
        Some(Commands::Render {
            project,
            output,
            width,
            height,
            shading,
            quad_view,
        }) => {
            let mut engine = CommandEngine::studio_default();
            if let Some(ref p) = project {
                engine.load_project(p, bary_command::CommandSource::System)?;
            }
            let mode = match shading.to_ascii_lowercase().as_str() {
                "wireframe" => ShadingMode::Wireframe,
                "normals" => ShadingMode::Normals,
                "depth" => ShadingMode::Depth,
                "entity_id" => ShadingMode::EntityId,
                "unlit" => ShadingMode::Unlit,
                _ => ShadingMode::Pbr,
            };
            let ctx = GpuContext::new_headless()?;
            let mut renderer = BaryRenderer::new(ctx);
            let frame = renderer.render_offscreen(
                engine.scene(),
                &OffscreenRenderRequest {
                    width,
                    height,
                    shading: mode,
                    quad_view,
                    ..Default::default()
                },
            )?;
            frame
                .save_png(&output)
                .map_err(|e| anyhow::anyhow!("failed to save PNG: {e}"))?;
            eprintln!(
                "Rendered {}x{} ({:?}) in {:.2} ms ({} tris, lum={:.3}) -> {}",
                frame.width,
                frame.height,
                mode,
                frame.render_ms,
                frame.triangles,
                frame.mean_luminance(),
                output
            );
        }
        Some(Commands::Pathtrace {
            project,
            output,
            width,
            height,
            samples,
            bounces,
            denoise,
        }) => {
            let mut engine = CommandEngine::studio_default();
            if let Some(ref p) = project {
                engine.load_project(p, bary_command::CommandSource::System)?;
            }
            let ctx = GpuContext::new_headless()?;
            let mut pt = GpuPathTracer::new(ctx);
            let frame = pt.render_offline(
                engine.scene(),
                &PathTraceConfig {
                    width,
                    height,
                    samples,
                    max_bounces: bounces,
                    denoise,
                    ..Default::default()
                },
            )?;
            frame
                .save_png(&output)
                .map_err(|e| anyhow::anyhow!("failed to save path-traced PNG: {e}"))?;
            eprintln!(
                "GPU PathTraced {}x{} @ {} SPP ({} bounces, denoise={}) in {:.2} ms ({} tris, lum={:.3}) -> {}",
                frame.width,
                frame.height,
                samples,
                bounces,
                denoise,
                frame.render_ms,
                frame.triangles,
                frame.mean_luminance(),
                output
            );
        }
        Some(Commands::Run {
            script,
            file,
            project,
        }) => {
            let src = if let Some(path) = file {
                std::fs::read_to_string(&path)?
            } else if let Some(s) = script {
                s
            } else {
                let mut buf = String::new();
                std::io::stdin().read_to_string(&mut buf)?;
                buf
            };
            let mut engine = CommandEngine::studio_default();
            if let Some(ref p) = project {
                engine.load_project(p, bary_command::CommandSource::System)?;
            }
            let backend: Arc<dyn bary_mcp::ViewportBackend> =
                match GpuViewportBackend::new_headless() {
                    Ok(gpu) => Arc::new(gpu),
                    Err(_) => Arc::new(bary_mcp::CpuViewportBackend),
                };
            let shared = SharedEngine::new(Arc::new(Mutex::new(engine)), backend, None);
            let res = bary_mcp::execute_bary_pipe(&shared, &src)
                .map_err(|e| anyhow::anyhow!("Bary-Pipe error: {e}"))?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
    }
    Ok(())
}

/// Zero-dependency stdio-to-HTTP JSON-RPC 2.0 bridge so Claude Desktop / Antigravity / Cursor
/// can drive a live running Bary Studio Desktop Workbench window over stdio!
fn run_stdio_to_http_bridge(target: &str) -> anyhow::Result<()> {
    let host_port = target
        .trim_start_matches("http://")
        .trim_end_matches("/mcp")
        .trim_end_matches('/');

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let body = trimmed.as_bytes();
        let mut stream = TcpStream::connect(host_port)?;
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(req.as_bytes())?;
        stream.write_all(body)?;
        stream.flush()?;

        let mut resp_bytes = Vec::new();
        stream.read_to_end(&mut resp_bytes)?;
        let resp_str = String::from_utf8_lossy(&resp_bytes);
        if let Some((_, resp_body)) = resp_str.split_once("\r\n\r\n") {
            let clean = resp_body.trim();
            if !clean.is_empty() && clean != "{}" {
                writeln!(out, "{clean}")?;
                out.flush()?;
            }
        }
    }
    Ok(())
}
