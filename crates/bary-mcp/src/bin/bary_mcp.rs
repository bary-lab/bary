//! `bary-mcp` — Ultra-Lightweight Headless GPU Cinema Path-Tracer & AI MCP Server (< 10 MB!).
//! Zero desktop GUI (`egui`/`winit`) overhead: built specifically for Claude Code, Cursor, Codex,
//! and headless Linux/macOS/Windows render pipelines.

use bary_command::CommandEngine;
use bary_mcp::{
    CpuViewportBackend, GpuViewportBackend, McpDispatcher, SharedEngine, ViewportBackend,
    execute_bary_pipe, serve_stdio,
};
use std::sync::{Arc, Mutex};

fn print_help() {
    println!(
        "bary-mcp {} — AI-Native Headless GPU Cinema 3D Engine & MCP Server\n\n\
         USAGE:\n\
         \x20 bary-mcp [--stdio] [--project <file.barys>]   Start JSON-RPC 2.0 MCP server (default)\n\
         \x20 bary-mcp run '<bary-pipe-script>'             Execute a Bary-Pipe 3D/CAD/Cinema script\n\
         \x20 bary-mcp run -f <scene.bary>                  Execute a Bary-Pipe script file\n\
         \x20 bary-mcp --version | --help\n\n\
         EXAMPLE:\n\
         \x20 bary-mcp run 'clear(); $p = bevel_box(2,0.25,2) | ground() | mat(\"nero_marble\"); gear(36,0.6,0.08) | place(on=\"$p.top\") | mat(\"rose_gold\"); env(\"luxury_studio\"); render(\"hero.png\", w=1280, h=720, spp=64)'",
        env!("CARGO_PKG_VERSION")
    );
}

fn make_shared(project: Option<&str>, prefer_cpu: bool) -> Result<SharedEngine, String> {
    let mut engine = CommandEngine::studio_default();
    if let Some(p) = project {
        engine
            .load_project(p, bary_command::CommandSource::System)
            .map_err(|e| e.to_string())?;
    }
    let backend: Arc<dyn ViewportBackend> = if prefer_cpu {
        Arc::new(CpuViewportBackend)
    } else {
        match GpuViewportBackend::new_headless() {
            Ok(gpu) => Arc::new(gpu),
            Err(err) => {
                eprintln!("[bary-mcp] GPU unavailable ({err}); falling back to CPU studio rasterizer");
                Arc::new(CpuViewportBackend)
            }
        }
    };
    Ok(SharedEngine::new(Arc::new(Mutex::new(engine)), backend, None))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut project: Option<String> = None;
    let mut prefer_cpu = false;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return;
            }
            "-V" | "--version" => {
                println!("bary-mcp {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--cpu" => {
                prefer_cpu = true;
                i += 1;
            }
            "--stdio" => {
                i += 1;
            }
            "--project" | "-p" => {
                if let Some(p) = args.get(i + 1) {
                    project = Some(p.clone());
                    i += 2;
                } else {
                    eprintln!("error: --project requires a path");
                    std::process::exit(2);
                }
            }
            "run" => {
                let rest = &args[i + 1..];
                let script = if rest.first().map(|s| s.as_str()) == Some("-f")
                    || rest.first().map(|s| s.as_str()) == Some("--file")
                {
                    let Some(path) = rest.get(1) else {
                        eprintln!("error: run -f requires a script file path");
                        std::process::exit(2);
                    };
                    match std::fs::read_to_string(path) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("error reading '{path}': {e}");
                            std::process::exit(1);
                        }
                    }
                } else if !rest.is_empty() {
                    rest.join(" ")
                } else {
                    use std::io::Read;
                    let mut buf = String::new();
                    if let Err(e) = std::io::stdin().read_to_string(&mut buf) {
                        eprintln!("error reading stdin: {e}");
                        std::process::exit(1);
                    }
                    buf
                };

                let shared = match make_shared(project.as_deref(), prefer_cpu) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error initializing engine: {e}");
                        std::process::exit(1);
                    }
                };
                match execute_bary_pipe(&shared, &script) {
                    Ok(res) => {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&res).unwrap_or_else(|_| res.to_string())
                        );
                        return;
                    }
                    Err(e) => {
                        eprintln!("Bary-Pipe error: {e}");
                        std::process::exit(1);
                    }
                }
            }
            other => {
                eprintln!("unknown argument '{other}'. Run `bary-mcp --help`.");
                std::process::exit(2);
            }
        }
    }

    let shared = match make_shared(project.as_deref(), prefer_cpu) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error initializing bary-mcp: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = serve_stdio(McpDispatcher::new(shared)) {
        eprintln!("bary-mcp stdio error: {e}");
        std::process::exit(1);
    }
}
