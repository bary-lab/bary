//! Compile-time MCP tool schema minifier & deflate compressor.
//! Keeps `schemas/tools_full.json` & `schemas/tools_slim.json` human-readable while
//! eliminating 1,190+ lines of `serde_json::json!()` macro codegen (~100+ KiB in `bary`).

use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    let out_path = Path::new(&out_dir);

    println!("cargo:rerun-if-changed=schemas/tools_full.json");

    let full_src = fs::read_to_string("schemas/tools_full.json").expect("read tools_full.json");
    let full_val: serde_json::Value =
        serde_json::from_str(&full_src).expect("parse tools_full.json");
    let full_min = serde_json::to_vec(&full_val).expect("minify tools_full.json");
    let full_deflated = miniz_oxide::deflate::compress_to_vec(&full_min, 10);
    fs::write(out_path.join("tools_full.bin"), full_deflated).expect("write tools_full.bin");
}
