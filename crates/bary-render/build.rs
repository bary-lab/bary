//! Compile-time zero-dependency WGSL comment & whitespace minifier.
//! Keeps `src/shaders/*.wgsl` 100% readable while trimming ~75 KiB from `bary` & `bary-pro`.

use std::env;
use std::fs;
use std::path::Path;

const SHADERS: &[&str] = &[
    "pathtrace.wgsl",
    "svgf.wgsl",
    "denoise.wgsl",
    "postprocess.wgsl",
    "pbr.wgsl",
    "shadow.wgsl",
    "sky.wgsl",
    "grid.wgsl",
    "gizmo.wgsl",
];

fn minify_wgsl(src: &str) -> String {
    let mut out = String::with_capacity(src.len() * 2 / 3);
    for raw_line in src.lines() {
        let code = match raw_line.find("//") {
            Some(idx) => &raw_line[..idx],
            None => raw_line,
        };
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Collapse runs of internal spaces/tabs to single space
        let mut prev_ws = false;
        for ch in trimmed.chars() {
            if ch == ' ' || ch == '\t' {
                if !prev_ws {
                    out.push(' ');
                    prev_ws = true;
                }
            } else {
                out.push(ch);
                prev_ws = false;
            }
        }
        out.push('\n');
    }
    out
}

fn main() {
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    let dst_dir = Path::new(&out_dir).join("shaders");
    fs::create_dir_all(&dst_dir).expect("create OUT_DIR/shaders");

    for &name in SHADERS {
        let src_path = Path::new("src/shaders").join(name);
        println!("cargo:rerun-if-changed={}", src_path.display());
        let src = fs::read_to_string(&src_path).expect("read wgsl shader");
        let min = minify_wgsl(&src);
        fs::write(dst_dir.join(name), min).expect("write minified wgsl");
    }
}
