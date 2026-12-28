//! Build-time whitespace trim + raw-deflate compression for `web_viewer.html`.
//! Keeps `web_viewer.html` readable while trimming exported standalone HTML (< 40 KB)
//! and cutting ~25 KiB of static ASCII from `bary` & `bary-pro` (`0 B` in `bary-lite`).

use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let src_path = Path::new("src/web_viewer.html");
    println!("cargo:rerun-if-changed={}", src_path.display());
    let src = fs::read_to_string(src_path).expect("read src/web_viewer.html");
    let compact: String = src
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let compressed = miniz_oxide::deflate::compress_to_vec(compact.as_bytes(), 10);
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    fs::write(Path::new(&out_dir).join("web_viewer.z"), compressed)
        .expect("write OUT_DIR/web_viewer.z");
}
