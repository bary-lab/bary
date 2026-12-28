//! Build-time raw-deflate compression for the embedded `web_viewer.html` template.
//! Saves ~25 KiB of static ASCII HTML/JS/WGSL in `bary` & `bary-pro` (`0 B` in `bary-lite`).

use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let src_path = Path::new("src/web_viewer.html");
    println!("cargo:rerun-if-changed={}", src_path.display());
    let src = fs::read(src_path).expect("read src/web_viewer.html");
    let compressed = miniz_oxide::deflate::compress_to_vec(&src, 10);
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    fs::write(Path::new(&out_dir).join("web_viewer.z"), compressed)
        .expect("write OUT_DIR/web_viewer.z");
}
