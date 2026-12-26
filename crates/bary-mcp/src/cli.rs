//! Unified zero-bloat CLI runner shared by `bary` (3.71 MiB GPU Cinema + CAD + Slim MCP),
//! `bary-pro` (53 MiB self-contained Cinema Pro + Apache-2.0 OIDN 2.5), and `bary-lite` (865 KiB Zero-GPU Pure-CPU CAD + CPU PT).

use crate::dsl::{PipeOptions, execute_bary_pipe_with_options};
use crate::eval::{BARY_PIPE_SPEC, eval_scene_json};
use crate::server::{McpDispatcher, McpToolProfile, serve_stdio};
use crate::state::{CpuViewportBackend, SharedEngine, ViewportBackend};
#[cfg(feature = "gpu")]
use crate::state::LazyGpuViewportBackend;
use bary_command::CommandEngine;
use serde_json::json;
use std::io::{IsTerminal, Read};
use std::sync::{Arc, Mutex};

pub struct CliBrand {
    pub bin_name: &'static str,
    pub tagline: &'static str,
    pub gpu_capable: bool,
    pub neural_denoiser_default: bool,
}

fn print_help(brand: &CliBrand) {
    let bin = brand.bin_name;
    println!(
        "{bin} {} — {}\n\n\
         USAGE:\n\
         \x20 {bin} mcp [--full-tools] [--cpu] [--project <f>]   Start MCP stdio server (default: 5 slim tools, < 1,000 tokens)\n\
         \x20 {bin} run <file.bary | -f file.bary | 'script'>    Run a Bary-Pipe 3D/CAD/Cinema script\n\
         \x20 {bin} eval <file.bary | 'script'> [--autofix]      Zero-GPU fast topology, volume, watertight & verify-3d JSON check\n\
         \x20 {bin} render <file.bary> -o <out.png> [options]    Render a script directly (--w --h --spp --bounces --fast --quad --preview --cpu)\n\
         \x20 {bin} export <file.bary> -o <out.ext>              Export directly to .stl/.3mf/.step/.svg/.glb/.obj/.usda/.html/.bary.json\n\
         \x20 {bin} spec                                         Print compact (~850 token) Bary-Pipe LLM spec\n\
         \x20 {bin} --version | --help\n\n\
         QUICK START:\n\
         \x20 claude mcp add bary -- {bin} mcp\n\
         \x20 {bin} eval examples/cad_bracket.bary\n\
         \x20 {bin} run examples/showcase_chronometer.bary",
        env!("CARGO_PKG_VERSION"),
        brand.tagline
    );
}

fn make_shared(
    project: Option<&str>,
    prefer_cpu: bool,
    gpu_capable: bool,
    neural_denoiser_default: bool,
) -> Result<SharedEngine, String> {
    let mut engine = CommandEngine::studio_default();
    if let Some(p) = project {
        engine
            .load_project(p, bary_command::CommandSource::System)
            .map_err(|e| e.to_string())?;
    }
    let backend: Arc<dyn ViewportBackend> = if prefer_cpu || !gpu_capable {
        Arc::new(CpuViewportBackend)
    } else {
        #[cfg(feature = "gpu")]
        {
            Arc::new(LazyGpuViewportBackend::new_with_neural_denoiser(
                neural_denoiser_default,
            ))
        }
        #[cfg(not(feature = "gpu"))]
        {
            let _ = neural_denoiser_default;
            Arc::new(CpuViewportBackend)
        }
    };
    Ok(SharedEngine::new(Arc::new(Mutex::new(engine)), backend, None))
}

/// Resolve a script from `-f <path>`, a file path ending in `.bary`/`.pipe` (or existing file),
/// an inline script string, or stdin when empty (returning empty immediately when a `--project`
/// was loaded and no inline/stdin script is supplied so `-p scene.barys` never hangs on stdin!).
fn read_script_arg(args: &[String], has_project: bool) -> Result<String, String> {
    if args.is_empty() {
        if has_project {
            return Ok(String::new());
        }
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("error reading stdin: {e}"))?;
        return Ok(buf);
    }
    if args[0] == "-f" || args[0] == "--file" {
        let path = args
            .get(1)
            .ok_or_else(|| "missing script file path after -f/--file".to_string())?;
        return std::fs::read_to_string(path).map_err(|e| format!("error reading '{path}': {e}"));
    }
    if args.len() == 1 {
        let candidate = &args[0];
        let lower = candidate.to_ascii_lowercase();
        let p = std::path::Path::new(candidate);
        if p.is_file() || lower.ends_with(".bary") || lower.ends_with(".pipe") {
            return std::fs::read_to_string(p)
                .map_err(|e| format!("error reading '{candidate}': {e}"));
        }
    }
    Ok(args.join(" "))
}

pub fn run_cli(brand: CliBrand) -> ! {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut project: Option<String> = None;
    let mut prefer_cpu = !brand.gpu_capable;
    let mut neural_denoiser = brand.neural_denoiser_default;
    let mut full_tools = false;
    let mut explicit_mcp = false;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_help(&brand);
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("{} {}", brand.bin_name, env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "spec" => {
                print!("{BARY_PIPE_SPEC}");
                std::process::exit(0);
            }
            "--cpu" => {
                prefer_cpu = true;
                i += 1;
            }
            "--oidn" => {
                neural_denoiser = true;
                i += 1;
            }
            "--svgf" => {
                neural_denoiser = false;
                i += 1;
            }
            "--full-tools" | "--full" => {
                full_tools = true;
                i += 1;
            }
            "--slim" => {
                full_tools = false;
                i += 1;
            }
            "--stdio" => {
                explicit_mcp = true;
                i += 1;
            }
            "mcp" => {
                explicit_mcp = true;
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
                let mut rest = Vec::new();
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-h" | "--help" => {
                            print_help(&brand);
                            std::process::exit(0);
                        }
                        "--cpu" => {
                            prefer_cpu = true;
                            j += 1;
                        }
                        "--oidn" => {
                            neural_denoiser = true;
                            j += 1;
                        }
                        "--svgf" => {
                            neural_denoiser = false;
                            j += 1;
                        }
                        "--project" | "-p" => {
                            if let Some(p) = args.get(j + 1) {
                                project = Some(p.clone());
                                j += 2;
                            } else {
                                eprintln!("error: --project requires a path");
                                std::process::exit(2);
                            }
                        }
                        _ => {
                            rest.push(args[j].clone());
                            j += 1;
                        }
                    }
                }
                let script = match read_script_arg(&rest, project.is_some()) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
                let shared = match make_shared(project.as_deref(), prefer_cpu, brand.gpu_capable, neural_denoiser) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error initializing engine: {e}");
                        std::process::exit(1);
                    }
                };
                match execute_bary_pipe_with_options(&shared, &script, PipeOptions::default()) {
                    Ok(res) => {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&res).unwrap_or_else(|_| res.to_string())
                        );
                        std::process::exit(0);
                    }
                    Err(e) => {
                        eprintln!("Bary-Pipe error: {e}");
                        std::process::exit(1);
                    }
                }
            }
            "eval" => {
                let mut autofix = false;
                let mut rest = Vec::new();
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-h" | "--help" => {
                            print_help(&brand);
                            std::process::exit(0);
                        }
                        "--autofix" | "--fix" => {
                            autofix = true;
                            j += 1;
                        }
                        "--json" => {
                            j += 1;
                        }
                        "--project" | "-p" => {
                            if let Some(p) = args.get(j + 1) {
                                project = Some(p.clone());
                                j += 2;
                            } else {
                                eprintln!("error: --project requires a path");
                                std::process::exit(2);
                            }
                        }
                        _ => {
                            rest.push(args[j].clone());
                            j += 1;
                        }
                    }
                }
                let script = match read_script_arg(&rest, project.is_some()) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
                // Pure CPU: zero GPU initialization overhead!
                let shared = match make_shared(project.as_deref(), true, false, false) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error initializing engine: {e}");
                        std::process::exit(1);
                    }
                };
                if !script.trim().is_empty()
                    && let Err(e) = execute_bary_pipe_with_options(
                        &shared,
                        &script,
                        PipeOptions {
                            skip_renders: true,
                            skip_exports: true,
                        },
                    )
                {
                    eprintln!("Bary-Pipe error: {e}");
                    std::process::exit(1);
                }
                match eval_scene_json(&shared, autofix) {
                    Ok(res) => {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&res).unwrap_or_else(|_| res.to_string())
                        );
                        std::process::exit(0);
                    }
                    Err(e) => {
                        eprintln!("eval error: {e}");
                        std::process::exit(1);
                    }
                }
            }
            "render" => {
                let mut out_path = String::from("bary_render.png");
                let mut w: u32 = 1280;
                let mut h: u32 = 720;
                let mut spp: u32 = 64;
                let mut bounces: u32 = 8;
                let mut fast = false;
                let mut quad = false;
                let mut preview = false;
                let mut rest = Vec::new();
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-h" | "--help" => {
                            print_help(&brand);
                            std::process::exit(0);
                        }
                        "--project" | "-p" => {
                            if let Some(p) = args.get(j + 1) {
                                project = Some(p.clone());
                                j += 2;
                            } else {
                                eprintln!("error: --project requires a path");
                                std::process::exit(2);
                            }
                        }
                        "-o" | "--out" | "--output" => {
                            if let Some(p) = args.get(j + 1) {
                                out_path = p.clone();
                                j += 2;
                            } else {
                                eprintln!("error: -o requires output PNG path");
                                std::process::exit(2);
                            }
                        }
                        "--w" | "--width" => {
                            w = args.get(j + 1).and_then(|s| s.parse().ok()).unwrap_or(w);
                            j += 2;
                        }
                        "--h" | "--height" => {
                            h = args.get(j + 1).and_then(|s| s.parse().ok()).unwrap_or(h);
                            j += 2;
                        }
                        "--spp" | "--samples" => {
                            spp = args.get(j + 1).and_then(|s| s.parse().ok()).unwrap_or(spp);
                            j += 2;
                        }
                        "--bounces" => {
                            bounces = args
                                .get(j + 1)
                                .and_then(|s| s.parse().ok())
                                .unwrap_or(bounces);
                            j += 2;
                        }
                        "--fast" => {
                            fast = true;
                            j += 1;
                        }
                        "--quad" => {
                            quad = true;
                            j += 1;
                        }
                        "--preview" | "--raster" => {
                            preview = true;
                            j += 1;
                        }
                        "--cpu" => {
                            prefer_cpu = true;
                            j += 1;
                        }
                        "--oidn" => {
                            neural_denoiser = true;
                            j += 1;
                        }
                        "--svgf" => {
                            neural_denoiser = false;
                            j += 1;
                        }
                        _ => {
                            rest.push(args[j].clone());
                            j += 1;
                        }
                    }
                }
                if fast {
                    spp = spp.min(16);
                    bounces = bounces.min(4);
                }
                let script = match read_script_arg(&rest, project.is_some()) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
                let shared = match make_shared(project.as_deref(), prefer_cpu, brand.gpu_capable, neural_denoiser) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error initializing engine: {e}");
                        std::process::exit(1);
                    }
                };
                if !script.trim().is_empty()
                    && let Err(e) = execute_bary_pipe_with_options(
                        &shared,
                        &script,
                        PipeOptions {
                            skip_renders: true,
                            skip_exports: true,
                        },
                    )
                {
                    eprintln!("Bary-Pipe error: {e}");
                    std::process::exit(1);
                }
                let mode = if quad {
                    "quad"
                } else if preview {
                    "cpu"
                } else if fast {
                    "fast"
                } else {
                    "pathtrace"
                };
                let out = crate::tools::call_tool(
                    &shared,
                    "bary_render",
                    json!({
                        "mode": mode,
                        "width": w,
                        "height": h,
                        "samples": spp,
                        "bounces": bounces,
                        "save_path": out_path,
                        "include_image": false
                    }),
                );
                if out.is_error == Some(true) {
                    eprintln!("render error: {:?}", out.content);
                    std::process::exit(1);
                }
                if let Some(crate::protocol::ToolContent::Text { text }) = out.content.first() {
                    println!("{text}");
                }
                std::process::exit(0);
            }
            "export" => {
                let mut out_path: Option<String> = None;
                let mut rest = Vec::new();
                let mut j = i + 1;
                while j < args.len() {
                    match args[j].as_str() {
                        "-h" | "--help" => {
                            print_help(&brand);
                            std::process::exit(0);
                        }
                        "--project" | "-p" => {
                            if let Some(p) = args.get(j + 1) {
                                project = Some(p.clone());
                                j += 2;
                            } else {
                                eprintln!("error: --project requires a path");
                                std::process::exit(2);
                            }
                        }
                        "-o" | "--out" | "--output" => {
                            out_path = args.get(j + 1).cloned();
                            j += 2;
                        }
                        _ => {
                            rest.push(args[j].clone());
                            j += 1;
                        }
                    }
                }
                let Some(out_path) = out_path else {
                    eprintln!("error: export requires -o <output.stl|.3mf|.step|.svg|.glb|.obj|.usda|.html|.bary.json>");
                    std::process::exit(2);
                };
                let script = match read_script_arg(&rest, project.is_some()) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("{e}");
                        std::process::exit(1);
                    }
                };
                // Pure CPU: zero GPU initialization overhead!
                let shared = match make_shared(project.as_deref(), true, false, false) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error initializing engine: {e}");
                        std::process::exit(1);
                    }
                };
                if !script.trim().is_empty()
                    && let Err(e) = execute_bary_pipe_with_options(
                        &shared,
                        &script,
                        PipeOptions {
                            skip_renders: true,
                            skip_exports: true,
                        },
                    )
                {
                    eprintln!("Bary-Pipe error: {e}");
                    std::process::exit(1);
                }
                let out = crate::tools::call_tool(
                    &shared,
                    "bary_scene",
                    json!({ "action": "export", "path": out_path }),
                );
                if out.is_error == Some(true) {
                    eprintln!("export error: {:?}", out.content);
                    std::process::exit(1);
                }
                if let Some(crate::protocol::ToolContent::Text { text }) = out.content.first() {
                    println!("{text}");
                }
                std::process::exit(0);
            }
            other => {
                eprintln!(
                    "unknown argument '{other}'. Run `{} --help`.",
                    brand.bin_name
                );
                std::process::exit(2);
            }
        }
    }

    // If invoked interactively in a terminal with no subcommand, show crisp help instead of hanging on stdin.
    if !explicit_mcp && std::io::stdin().is_terminal() {
        print_help(&brand);
        std::process::exit(0);
    }

    let shared = match make_shared(project.as_deref(), prefer_cpu, brand.gpu_capable, neural_denoiser) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error initializing {}: {e}", brand.bin_name);
            std::process::exit(1);
        }
    };
    let profile = if full_tools {
        McpToolProfile::Full
    } else {
        McpToolProfile::Slim
    };
    if let Err(e) = serve_stdio(McpDispatcher::with_profile(shared, profile)) {
        eprintln!("{} stdio error: {e}", brand.bin_name);
        std::process::exit(1);
    }
    std::process::exit(0);
}
