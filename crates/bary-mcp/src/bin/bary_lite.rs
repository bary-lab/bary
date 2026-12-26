//! `bary-lite` — Ultra-Tiny Zero-GPU Pure-Rust Headless 3D/CAD Engine & MCP Server (~2 MB!).
//! Zero `wgpu`, zero `egui`, zero `tokio`, zero GPU drivers required: runs in any Linux container,
//! CI runner, SSH server, or Mac/Windows terminal. Exports watertight Binary STL, 3MF, GLB, OBJ,
//! OpenUSD (.usda), dimensioned 4-view SVG CAD blueprints, <40KB interactive HTML, and CPU PNGs!

use bary_command::CommandEngine;
use bary_mcp::{
    CpuViewportBackend, McpDispatcher, SharedEngine, execute_bary_pipe, serve_stdio,
};
use std::sync::{Arc, Mutex};

fn print_help() {
    println!(
        "bary-lite {} — Ultra-Tiny Zero-GPU Pure-Rust 3D/CAD Engine & MCP Server\n\n\
         USAGE:\n\
         \x20 bary-lite [--stdio] [--project <file.barys>]  Start zero-GPU JSON-RPC 2.0 MCP server\n\
         \x20 bary-lite run '<bary-pipe-script>'            Execute a Bary-Pipe CAD script\n\
         \x20 bary-lite run -f <part.bary>                  Execute a Bary-Pipe script file\n\
         \x20 bary-lite --version | --help\n\n\
         EXAMPLE:\n\
         \x20 bary-lite run 'clear(); box(2,0.5,2) | cut(cyl(0.45,1.2)) | export(\"bracket.stl\") | export(\"bracket.3mf\") | export(\"bracket.svg\") | render(\"preview.png\", w=800, h=600, mode=\"cpu\")'",
        env!("CARGO_PKG_VERSION")
    );
}

fn make_shared(project: Option<&str>) -> Result<SharedEngine, String> {
    let mut engine = CommandEngine::studio_default();
    if let Some(p) = project {
        engine
            .load_project(p, bary_command::CommandSource::System)
            .map_err(|e| e.to_string())?;
    }
    Ok(SharedEngine::new(
        Arc::new(Mutex::new(engine)),
        Arc::new(CpuViewportBackend),
        None,
    ))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut project: Option<String> = None;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return;
            }
            "-V" | "--version" => {
                println!("bary-lite {}", env!("CARGO_PKG_VERSION"));
                return;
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

                let shared = match make_shared(project.as_deref()) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error initializing bary-lite: {e}");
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
                eprintln!("unknown argument '{other}'. Run `bary-lite --help`.");
                std::process::exit(2);
            }
        }
    }

    let shared = match make_shared(project.as_deref()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error initializing bary-lite: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = serve_stdio(McpDispatcher::new(shared)) {
        eprintln!("bary-lite stdio error: {e}");
        std::process::exit(1);
    }
}
