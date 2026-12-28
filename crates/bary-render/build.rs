//! Compile-time zero-dependency WGSL comment & whitespace minifier.
//! Keeps `src/shaders/*.wgsl` 100% readable while trimming ~75 KiB from `bary` & `bary-pro`.

use std::env;
use std::fs;
use std::path::Path;

const SHADERS: &[&str] = &[
    "procedural_common.wgsl",
    "pathtrace.wgsl",
    "svgf.wgsl",
    "postprocess.wgsl",
    "pbr.wgsl",
    "shadow.wgsl",
    "sky.wgsl",
    "grid.wgsl",
    "gizmo.wgsl",
];

fn minify_wgsl(src: &str) -> String {
    let mut out = String::with_capacity(src.len() / 2);
    let mut prev_ch: Option<char> = None;
    let is_tight_punct = |c: char| {
        matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | ':' | '=' | '+' | '-' | '*' | '/' | '%' | '^' | '&' | '|' | '!' | '<' | '>'
        )
    };

    for raw_line in src.lines() {
        let code = match raw_line.find("//") {
            Some(idx) => &raw_line[..idx],
            None => raw_line,
        };
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(p) = prev_ch {
            // Join lines safely without space after terminators/braces
            if !matches!(p, ';' | '{' | '}' | ',' | '(' | '[') {
                out.push(' ');
                prev_ch = Some(' ');
            }
        }
        let chars: Vec<char> = trimmed.chars().collect();
        let len = chars.len();
        let mut i = 0;
        while i < len {
            let ch = chars[i];
            if ch == ' ' || ch == '\t' {
                while i + 1 < len && (chars[i + 1] == ' ' || chars[i + 1] == '\t') {
                    i += 1;
                }
                let next = chars.get(i + 1).copied();
                // Keep space if adjacent chars are both identifiers/keywords or could form a multi-char op (`- -`, `< <`, `> >`, `/ *`)
                let risky_pair = matches!(
                    (prev_ch, next),
                    (Some('/'), Some('/' | '*' | '='))
                        | (Some('-'), Some('-' | '>' | '='))
                        | (Some('+'), Some('+' | '='))
                        | (Some('&'), Some('&' | '='))
                        | (Some('|'), Some('|' | '='))
                        | (Some('<'), Some('<' | '='))
                        | (Some('>'), Some('>' | '='))
                        | (Some('=' | '!' | '*' | '%' | '^'), Some('='))
                );
                let drop_ws = !risky_pair
                    && (prev_ch == Some(' ')
                        || prev_ch.is_some_and(is_tight_punct)
                        || next.is_some_and(is_tight_punct));
                if !drop_ws {
                    out.push(' ');
                    prev_ch = Some(' ');
                }
            } else {
                out.push(ch);
                prev_ch = Some(ch);
            }
            i += 1;
        }
    }
    out
}

fn main() {
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    let dst_dir = Path::new(&out_dir).join("shaders");
    fs::create_dir_all(&dst_dir).expect("create OUT_DIR/shaders");

    let mut solid = String::with_capacity(128 * 1024);
    for (i, &name) in SHADERS.iter().enumerate() {
        let src_path = Path::new("src/shaders").join(name);
        println!("cargo:rerun-if-changed={}", src_path.display());
        let src = fs::read_to_string(&src_path).expect("read wgsl shader");
        if i > 0 {
            solid.push('\0');
        }
        solid.push_str(&minify_wgsl(&src));
    }
    let compressed = miniz_oxide::deflate::compress_to_vec(solid.as_bytes(), 10);
    fs::write(dst_dir.join("all_shaders.pack.z"), compressed).expect("write solid wgsl pack");
}
