//! `Bary-Pipe` — Declarative AI-Native 3D Modeling, Cinema Lighting & Rendering Pipe DSL.
//!
//! Lets LLMs (Claude Code, Cursor, Codex) and developers author complete CAD parts,
//! boolean assemblies, architectural scenes, studio lighting, 60-frame camera orbits,
//! and multi-format exports (`STL`, `3MF`, `SVG`, `GLB`, `HTML`, `PNG`) in a single
//! compact pipe script via the `bary_run` MCP tool or `bary-mcp run` / `bary-lite run` CLI!
//!
//! Example:
//! ```text
//! clear()
//! $base = bevel_box(2.4, 0.28, 2.4, r=0.03) | ground() | mat("nero_marble")
//! $gear = gear(teeth=36, r=0.65, thick=0.09, spokes=5) | place(on="$base.top") | mat("brushed_gold")
//! env("luxury_studio", exp=0.2)
//! cam(pos=[-2.0, 1.9, 2.8], target=[0, 0.35, 0], fov=36)
//! audit(autofix=true)
//! export("gear.stl")
//! export("gear.svg")
//! render("gear_hero.png", w=1280, h=720, spp=64)
//! ```

use crate::state::SharedEngine;
use crate::tools;
use bary_scene::EntityId;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::time::Instant;

// ============================================================================
// AST & Tokenizer
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Var(String),
    Str(String),
    Num(f64),
    Bool(bool),
    Pipe,
    Eq,
    Comma,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semi,
    Newline,
}

#[derive(Debug, Clone)]
enum ExprVal {
    Num(f64),
    Str(String),
    Bool(bool),
    Var(String),
    List(Vec<ExprVal>),
    Call(CallExpr),
}

#[derive(Debug, Clone)]
struct CallExpr {
    name: String,
    pos: Vec<ExprVal>,
    kw: Vec<(String, ExprVal)>,
}

#[derive(Debug, Clone)]
struct Statement {
    bind: Option<String>,
    chain: Vec<CallExpr>,
}

fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut out = Vec::new();
    let mut paren_depth = 0i32;
    let mut bracket_depth = 0i32;

    while i < n {
        let c = bytes[i] as char;
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            continue;
        }
        if c == '#' || (c == '/' && i + 1 < n && bytes[i + 1] == b'/') {
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == '\n' {
            i += 1;
            if paren_depth == 0 && bracket_depth == 0 {
                out.push(Token::Newline);
            }
            continue;
        }
        if c == '|' {
            out.push(Token::Pipe);
            i += 1;
            continue;
        }
        if c == '=' {
            out.push(Token::Eq);
            i += 1;
            continue;
        }
        if c == ',' {
            out.push(Token::Comma);
            i += 1;
            continue;
        }
        if c == ';' {
            out.push(Token::Semi);
            i += 1;
            continue;
        }
        if c == '(' {
            paren_depth += 1;
            out.push(Token::LParen);
            i += 1;
            continue;
        }
        if c == ')' {
            paren_depth = (paren_depth - 1).max(0);
            out.push(Token::RParen);
            i += 1;
            continue;
        }
        if c == '[' {
            bracket_depth += 1;
            out.push(Token::LBracket);
            i += 1;
            continue;
        }
        if c == ']' {
            bracket_depth = (bracket_depth - 1).max(0);
            out.push(Token::RBracket);
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            let quote = c;
            i += 1;
            let mut s = String::new();
            while i < n {
                let ch = bytes[i] as char;
                if ch == '\\' && i + 1 < n {
                    i += 1;
                    let esc = bytes[i] as char;
                    match esc {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        '\'' => s.push('\''),
                        other => s.push(other),
                    }
                    i += 1;
                    continue;
                }
                if ch == quote {
                    i += 1;
                    break;
                }
                s.push(ch);
                i += 1;
            }
            out.push(Token::Str(s));
            continue;
        }
        if c == '$' {
            i += 1;
            let start = i;
            while i < n
                && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            if i == start {
                return Err("expected variable name after '$'".to_string());
            }
            out.push(Token::Var(src[start..i].to_string()));
            continue;
        }
        if c.is_ascii_digit()
            || ((c == '-' || c == '+')
                && i + 1 < n
                && ((bytes[i + 1] as char).is_ascii_digit() || bytes[i + 1] == b'.'))
        {
            let start = i;
            if c == '-' || c == '+' {
                i += 1;
            }
            while i < n && ((bytes[i] as char).is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            if i < n && (bytes[i] == b'e' || bytes[i] == b'E') {
                i += 1;
                if i < n && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                while i < n && (bytes[i] as char).is_ascii_digit() {
                    i += 1;
                }
            }
            let num: f64 = src[start..i]
                .parse()
                .map_err(|_| format!("invalid number '{}'", &src[start..i]))?;
            out.push(Token::Num(num));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < n && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &src[start..i];
            match ident {
                "true" => out.push(Token::Bool(true)),
                "false" => out.push(Token::Bool(false)),
                _ => out.push(Token::Ident(ident.to_string())),
            }
            continue;
        }
        return Err(format!("unexpected character '{c}' in Bary-Pipe script"));
    }

    // Collapse newlines immediately before a leading `|` so multiline pipe chains work naturally!
    let mut cleaned = Vec::with_capacity(out.len());
    for tok in out {
        if tok == Token::Pipe {
            while matches!(cleaned.last(), Some(Token::Newline)) {
                cleaned.pop();
            }
        }
        cleaned.push(tok);
    }
    Ok(cleaned)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }
    fn peek_at(&self, off: usize) -> Option<&Token> {
        self.toks.get(self.pos + off)
    }
    fn next(&mut self) -> Option<Token> {
        if self.pos < self.toks.len() {
            let t = self.toks[self.pos].clone();
            self.pos += 1;
            Some(t)
        } else {
            None
        }
    }
    fn skip_seps(&mut self) {
        while matches!(self.peek(), Some(Token::Newline | Token::Semi)) {
            self.pos += 1;
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Statement>, String> {
        let mut stmts = Vec::new();
        self.skip_seps();
        while self.peek().is_some() {
            let bind = if let (Some(Token::Var(v)), Some(Token::Eq)) =
                (self.peek().cloned(), self.peek_at(1))
            {
                self.pos += 2;
                Some(v)
            } else {
                None
            };

            let mut chain = Vec::new();
            chain.push(self.parse_stage()?);
            while matches!(self.peek(), Some(Token::Pipe)) {
                self.pos += 1;
                chain.push(self.parse_stage()?);
            }
            stmts.push(Statement { bind, chain });
            self.skip_seps();
        }
        Ok(stmts)
    }

    fn parse_stage(&mut self) -> Result<CallExpr, String> {
        match self.next() {
            Some(Token::Ident(name)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.parse_call_args(name)
                } else {
                    Ok(CallExpr {
                        name,
                        pos: Vec::new(),
                        kw: Vec::new(),
                    })
                }
            }
            Some(Token::Var(v)) => Ok(CallExpr {
                name: "__ref".to_string(),
                pos: vec![ExprVal::Var(v)],
                kw: Vec::new(),
            }),
            other => Err(format!("expected command or variable, got {other:?}")),
        }
    }

    fn parse_call_args(&mut self, name: String) -> Result<CallExpr, String> {
        match self.next() {
            Some(Token::LParen) => {}
            other => return Err(format!("expected '(' after '{name}', got {other:?}")),
        }
        let mut pos = Vec::new();
        let mut kw = Vec::new();
        while !matches!(self.peek(), Some(Token::RParen) | None) {
            if let (Some(Token::Ident(k)), Some(Token::Eq)) =
                (self.peek().cloned(), self.peek_at(1))
            {
                self.pos += 2;
                let val = self.parse_value()?;
                kw.push((k, val));
            } else {
                pos.push(self.parse_value()?);
            }
            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
            } else {
                break;
            }
        }
        match self.next() {
            Some(Token::RParen) => Ok(CallExpr { name, pos, kw }),
            other => Err(format!("expected ')' closing '{name}', got {other:?}")),
        }
    }

    fn parse_value(&mut self) -> Result<ExprVal, String> {
        match self.next() {
            Some(Token::Num(n)) => Ok(ExprVal::Num(n)),
            Some(Token::Str(s)) => Ok(ExprVal::Str(s)),
            Some(Token::Bool(b)) => Ok(ExprVal::Bool(b)),
            Some(Token::Var(v)) => Ok(ExprVal::Var(v)),
            Some(Token::Ident(id)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    Ok(ExprVal::Call(self.parse_call_args(id)?))
                } else {
                    Ok(ExprVal::Str(id))
                }
            }
            Some(Token::LBracket) => {
                let mut items = Vec::new();
                while !matches!(self.peek(), Some(Token::RBracket) | None) {
                    items.push(self.parse_value()?);
                    if matches!(self.peek(), Some(Token::Comma)) {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                match self.next() {
                    Some(Token::RBracket) => Ok(ExprVal::List(items)),
                    other => Err(format!("expected ']', got {other:?}")),
                }
            }
            other => Err(format!("unexpected token in argument: {other:?}")),
        }
    }
}

// ============================================================================
// Argument Extraction Helpers
// ============================================================================

impl CallExpr {
    fn kw_val(&self, keys: &[&str]) -> Option<&ExprVal> {
        for k in keys {
            if let Some((_, v)) = self.kw.iter().find(|(n, _)| n == k) {
                return Some(v);
            }
        }
        None
    }

    fn num(&self, idx: usize, keys: &[&str], default: f32) -> f32 {
        if let Some(ExprVal::Num(n)) = self.kw_val(keys) {
            return *n as f32;
        }
        if let Some(ExprVal::Num(n)) = self.pos.get(idx) {
            return *n as f32;
        }
        default
    }

    fn opt_num(&self, idx: usize, keys: &[&str]) -> Option<f32> {
        if let Some(ExprVal::Num(n)) = self.kw_val(keys) {
            return Some(*n as f32);
        }
        if let Some(ExprVal::Num(n)) = self.pos.get(idx) {
            return Some(*n as f32);
        }
        None
    }

    fn u32_arg(&self, idx: usize, keys: &[&str], default: u32) -> u32 {
        self.num(idx, keys, default as f32).max(0.0).round() as u32
    }

    fn bool_arg(&self, idx: usize, keys: &[&str], default: bool) -> bool {
        if let Some(ExprVal::Bool(b)) = self.kw_val(keys) {
            return *b;
        }
        if let Some(ExprVal::Bool(b)) = self.pos.get(idx) {
            return *b;
        }
        default
    }

    fn str_arg(&self, idx: usize, keys: &[&str]) -> Option<String> {
        let v = self.kw_val(keys).or_else(|| self.pos.get(idx))?;
        match v {
            ExprVal::Str(s) => Some(s.clone()),
            ExprVal::Var(v) => Some(format!("${v}")),
            _ => None,
        }
    }

    fn vec3_arg(&self, idx: usize, keys: &[&str], default: [f32; 3]) -> [f32; 3] {
        if let Some(v) = self.kw_val(keys).or_else(|| self.pos.get(idx))
            && let Some(arr) = expr_to_vec3(v)
        {
            return arr;
        }
        // Also support 3 positional numbers `pos(x, y, z)`
        if self.pos.len() >= idx + 3
            && let (Some(ExprVal::Num(x)), Some(ExprVal::Num(y)), Some(ExprVal::Num(z))) = (
                self.pos.get(idx),
                self.pos.get(idx + 1),
                self.pos.get(idx + 2),
            )
        {
            return [*x as f32, *y as f32, *z as f32];
        }
        default
    }

    fn vec2_arg(&self, idx: usize, keys: &[&str], default: [f32; 2]) -> [f32; 2] {
        if let Some(ExprVal::List(items)) = self.kw_val(keys).or_else(|| self.pos.get(idx))
            && items.len() >= 2
            && let (ExprVal::Num(a), ExprVal::Num(b)) = (&items[0], &items[1])
        {
            return [*a as f32, *b as f32];
        }
        default
    }
}

fn expr_to_vec3(v: &ExprVal) -> Option<[f32; 3]> {
    match v {
        ExprVal::List(items) if items.len() >= 3 => {
            if let (ExprVal::Num(a), ExprVal::Num(b), ExprVal::Num(c)) =
                (&items[0], &items[1], &items[2])
            {
                return Some([*a as f32, *b as f32, *c as f32]);
            }
            None
        }
        ExprVal::Str(hex) => parse_hex_rgb(hex),
        _ => None,
    }
}

fn parse_hex_rgb(s: &str) -> Option<[f32; 3]> {
    let h = s.strip_prefix('#')?;
    if h.len() == 6 {
        let r = u8::from_str_radix(&h[0..2], 16).ok()? as f32 / 255.0;
        let g = u8::from_str_radix(&h[2..4], 16).ok()? as f32 / 255.0;
        let b = u8::from_str_radix(&h[4..6], 16).ok()? as f32 / 255.0;
        return Some([r, g, b]);
    }
    if h.len() == 3 {
        let r = u8::from_str_radix(&h[0..1], 16).ok()? as f32 / 15.0;
        let g = u8::from_str_radix(&h[1..2], 16).ok()? as f32 / 15.0;
        let b = u8::from_str_radix(&h[2..3], 16).ok()? as f32 / 15.0;
        return Some([r, g, b]);
    }
    None
}

fn expr_to_profile2(v: &ExprVal) -> Option<Vec<[f32; 2]>> {
    let ExprVal::List(rows) = v else {
        return None;
    };
    let mut pts = Vec::with_capacity(rows.len());
    for row in rows {
        if let ExprVal::List(pair) = row
            && pair.len() >= 2
            && let (ExprVal::Num(r), ExprVal::Num(y)) = (&pair[0], &pair[1])
        {
            pts.push([*r as f32, *y as f32]);
        }
    }
    if pts.len() >= 2 { Some(pts) } else { None }
}

// ============================================================================
// Bary-Pipe Executor
// ============================================================================

struct ExecState {
    vars: HashMap<String, EntityId>,
    mat_cache: HashMap<String, u64>,
    exports: Vec<Value>,
    renders: Vec<Value>,
    audit_report: Option<Value>,
    next_auto_idx: u32,
}

impl ExecState {
    fn new() -> Self {
        Self {
            vars: HashMap::new(),
            mat_cache: HashMap::new(),
            exports: Vec::new(),
            renders: Vec::new(),
            audit_report: None,
            next_auto_idx: 1,
        }
    }

    fn auto_name(&mut self, prefix: &str) -> String {
        let id = self.next_auto_idx;
        self.next_auto_idx += 1;
        format!("{prefix}_{id}")
    }

    fn resolve_entity(&self, shared: &SharedEngine, key: &str) -> Result<EntityId, String> {
        let clean = key.strip_prefix('$').unwrap_or(key);
        if let Some(&id) = self.vars.get(clean) {
            return Ok(id);
        }
        let eng = shared.engine.lock().map_err(|e| e.to_string())?;
        for (&id, ent) in &eng.scene().entities {
            if ent.name.eq_ignore_ascii_case(clean) {
                return Ok(id);
            }
        }
        Err(format!("unknown entity or variable '{key}'"))
    }
}

fn call_json(shared: &SharedEngine, tool: &str, args: Value) -> Result<Value, String> {
    let out = tools::call_tool_checked(shared, tool, args).map_err(|e| match e {
        tools::ToolDispatchError::UnknownTool(t) => format!("unknown tool '{t}'"),
        tools::ToolDispatchError::Execution(m) => m,
    })?;
    if out.is_error == Some(true) {
        let msg = out
            .content
            .first()
            .and_then(|c| match c {
                crate::protocol::ToolContent::Text { text } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| format!("tool '{tool}' failed"));
        return Err(msg);
    }
    let text = out
        .content
        .first()
        .and_then(|c| match c {
            crate::protocol::ToolContent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or("{}");
    Ok(serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text })))
}

fn run_creator(
    shared: &SharedEngine,
    state: &mut ExecState,
    stage: &CallExpr,
    preferred_name: Option<&str>,
) -> Result<Option<EntityId>, String> {
    let name_opt = stage
        .str_arg(99, &["name"])
        .or_else(|| preferred_name.map(String::from));
    let mut make_name = |pfx: &str| name_opt.clone().unwrap_or_else(|| state.auto_name(pfx));

    match stage.name.as_str() {
        "__ref" => {
            if let Some(ExprVal::Var(v)) = stage.pos.first() {
                return Ok(Some(state.resolve_entity(shared, v)?));
            }
            Err("invalid variable reference".to_string())
        }
        "clear" | "reset" => {
            let reset_studio = stage.bool_arg(0, &["studio", "reset_studio"], false);
            call_json(shared, "scene_clear", json!({ "reset_studio": reset_studio }))?;
            state.vars.clear();
            state.mat_cache.clear();
            Ok(None)
        }
        "box" | "cube" => {
            let (w, h, d) = if stage.name == "cube" && stage.pos.len() == 1 {
                let s = stage.num(0, &["size", "s"], 1.0);
                (s, s, s)
            } else {
                (
                    stage.num(0, &["w", "width"], 1.0),
                    stage.num(1, &["h", "height"], 1.0),
                    stage.num(2, &["d", "depth"], 1.0),
                )
            };
            let res = call_json(
                shared,
                "entity_create_primitive",
                json!({
                    "name": make_name("Box"),
                    "primitive": { "kind": "cube", "size": [w, h, d] }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "bevel_box" | "rbox" => {
            let w = stage.num(0, &["w", "width"], 1.0);
            let h = stage.num(1, &["h", "height"], 1.0);
            let d = stage.num(2, &["d", "depth"], 1.0);
            let r = stage.num(3, &["r", "bevel", "radius"], 0.03);
            let segs = stage.u32_arg(4, &["segs", "segments"], 3);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({
                    "name": make_name("BevelBox"),
                    "asset": { "asset": "beveled_box", "size": [w, h, d], "bevel": r, "segments": segs }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "sphere" => {
            let r = stage.num(0, &["r", "radius"], 0.5);
            let segs = stage.u32_arg(1, &["segs", "segments"], 32);
            let rings = stage.u32_arg(2, &["rings"], 16);
            let res = call_json(
                shared,
                "entity_create_primitive",
                json!({
                    "name": make_name("Sphere"),
                    "primitive": { "kind": "uv_sphere", "radius": r, "segments": segs, "rings": rings }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "cylinder" | "cyl" => {
            let r = stage.num(0, &["r", "radius"], 0.5);
            let h = stage.num(1, &["h", "height"], 1.0);
            let segs = stage.u32_arg(2, &["segs", "segments"], 36);
            let res = call_json(
                shared,
                "entity_create_primitive",
                json!({
                    "name": make_name("Cylinder"),
                    "primitive": { "kind": "cylinder", "radius": r, "height": h, "segments": segs }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "cone" => {
            let r = stage.num(0, &["r", "radius"], 0.5);
            let h = stage.num(1, &["h", "height"], 1.0);
            let segs = stage.u32_arg(2, &["segs", "segments"], 36);
            let res = call_json(
                shared,
                "entity_create_primitive",
                json!({
                    "name": make_name("Cone"),
                    "primitive": { "kind": "cone", "radius": r, "height": h, "segments": segs }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "torus" => {
            let major = stage.num(0, &["R", "major", "major_radius"], 0.6);
            let minor = stage.num(1, &["r", "minor", "minor_radius"], 0.18);
            let res = call_json(
                shared,
                "entity_create_primitive",
                json!({
                    "name": make_name("Torus"),
                    "primitive": { "kind": "torus", "major_radius": major, "minor_radius": minor, "major_segments": 48, "minor_segments": 24 }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "plane" => {
            let w = stage.num(0, &["w", "width"], 8.0);
            let d = stage.num(1, &["d", "depth"], 8.0);
            let res = call_json(
                shared,
                "entity_create_primitive",
                json!({
                    "name": make_name("Plane"),
                    "primitive": { "kind": "plane", "width": w, "depth": d, "subdivisions_x": 1, "subdivisions_z": 1 }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "lathe" => {
            let profile = stage
                .kw_val(&["profile", "pts"])
                .or_else(|| stage.pos.first())
                .and_then(expr_to_profile2)
                .ok_or_else(|| "lathe() requires profile=[[r0,y0],[r1,y1],...]".to_string())?;
            let segs = stage.u32_arg(1, &["segs", "segments"], 64);
            let flutes = stage.u32_arg(2, &["flutes", "flute_count"], 0);
            let amp = stage.num(3, &["amp", "flute_amp"], 0.0);
            let y_min = stage.num(4, &["y_min", "flute_y_min"], -1e6);
            let y_max = stage.num(5, &["y_max", "flute_y_max"], 1e6);
            let cap = stage.bool_arg(6, &["cap", "cap_ends"], true);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({
                    "name": make_name("Lathe"),
                    "asset": {
                        "asset": "lathe",
                        "profile": profile,
                        "segments": segs,
                        "flute_count": flutes,
                        "flute_amp": amp,
                        "flute_y_min": y_min,
                        "flute_y_max": y_max,
                        "cap_ends": cap
                    }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "gear" => {
            let teeth = stage.u32_arg(0, &["teeth", "t"], 32);
            let r = stage.num(1, &["r", "pitch_radius", "radius"], 0.5);
            let thick = stage.num(2, &["thick", "thickness", "h"], 0.08);
            let spokes = stage.u32_arg(3, &["spokes", "s"], 5);
            let bore = stage.num(4, &["bore", "bore_radius"], r * 0.16);
            let bevel = stage.num(5, &["bevel"], 0.008);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({
                    "name": make_name("Gear"),
                    "asset": {
                        "asset": "involute_gear",
                        "teeth": teeth,
                        "pitch_radius": r,
                        "thickness": thick,
                        "bore_radius": bore,
                        "spokes": spokes,
                        "bevel": bevel
                    }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "spring" => {
            let turns = stage.num(0, &["turns"], 4.5);
            let r0 = stage.num(1, &["r0", "inner", "inner_radius"], 0.10);
            let r1 = stage.num(2, &["r1", "outer", "outer_radius"], 0.42);
            let h = stage.num(3, &["h", "height"], 0.0);
            let wire = stage.num(4, &["wire", "wire_radius"], 0.012);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({
                    "name": make_name("Spring"),
                    "asset": {
                        "asset": "helical_spring",
                        "turns": turns,
                        "inner_radius": r0,
                        "outer_radius": r1,
                        "height": h,
                        "wire_radius": wire
                    }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "blade" | "hand" => {
            let len = stage.num(0, &["len", "length"], 0.65);
            let tail = stage.num(1, &["tail", "tail_length"], len * 0.22);
            let bw = stage.num(2, &["bw", "base_width", "w"], 0.07);
            let tw = stage.num(3, &["tw", "tip_width"], 0.006);
            let ridge = stage.num(4, &["ridge", "ridge_height"], 0.02);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({
                    "name": make_name("Blade"),
                    "asset": {
                        "asset": "faceted_blade",
                        "length": len,
                        "tail_length": tail,
                        "base_width": bw,
                        "tip_width": tw,
                        "ridge_height": ridge
                    }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "fluted_wall" | "backdrop" => {
            let w = stage.num(0, &["w", "width"], 4.8);
            let h = stage.num(1, &["h", "height"], 3.2);
            let d = stage.num(2, &["d", "depth"], 0.24);
            let flutes = stage.u32_arg(3, &["flutes"], 24);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({
                    "name": make_name("FlutedWall"),
                    "asset": { "asset": "fluted_backdrop", "width": w, "height": h, "depth": d, "flutes": flutes }
                }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "vase" => {
            let h = stage.num(0, &["h", "height"], 0.72);
            let r = stage.num(1, &["r", "radius"], 0.22);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({ "name": make_name("Vase"), "asset": { "asset": "sculpted_vase", "height": h, "radius": r } }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "bowl" => {
            let r = stage.num(0, &["r", "radius"], 0.34);
            let h = stage.num(1, &["h", "height"], 0.16);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({ "name": make_name("Bowl"), "asset": { "asset": "jade_bowl", "radius": r, "height": h } }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "cyclorama" => {
            let w = stage.num(0, &["w", "width"], 14.0);
            let d = stage.num(1, &["d", "depth"], 10.0);
            let h = stage.num(2, &["h", "height"], 7.0);
            let res = call_json(
                shared,
                "cinema_create_asset",
                json!({ "name": make_name("Cyclorama"), "asset": { "asset": "studio_cyclorama", "width": w, "depth": d, "height": h } }),
            )?;
            Ok(res["entity_id"].as_u64().map(EntityId))
        }
        "import" => {
            let path = stage
                .str_arg(0, &["path", "file"])
                .ok_or_else(|| "import() requires a file path".to_string())?;
            let res = call_json(shared, "io_import", json!({ "path": path }))?;
            let first = res["imported_entity_ids"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_u64())
                .map(EntityId);
            Ok(first)
        }
        "env" | "sky" | "studio" => {
            let preset = stage
                .str_arg(0, &["preset", "sky", "sky_model"])
                .unwrap_or_else(|| "luxury_studio".to_string());
            let mut env_args = Map::new();
            match preset.as_str() {
                "luxury_studio" => {
                    env_args.insert("sky_model".into(), json!("studio_softbox_dome"));
                    env_args.insert("ambient_intensity".into(), json!(0.35));
                    env_args.insert("tone_mapper".into(), json!("agx_punchy"));
                }
                "golden_hour" | "sunset" => {
                    env_args.insert("sky_model".into(), json!("nishita_physical"));
                    env_args.insert("sun_elevation_deg".into(), json!(14.0));
                    env_args.insert("sun_azimuth_deg".into(), json!(140.0));
                    env_args.insert("ambient_intensity".into(), json!(0.90));
                    env_args.insert("fog_density".into(), json!(0.003));
                    env_args.insert("tone_mapper".into(), json!("agx_punchy"));
                }
                "daylight" | "nishita" => {
                    env_args.insert("sky_model".into(), json!("nishita_physical"));
                    env_args.insert("sun_elevation_deg".into(), json!(34.0));
                    env_args.insert("sun_azimuth_deg".into(), json!(145.0));
                    env_args.insert("ambient_intensity".into(), json!(0.90));
                    env_args.insert("tone_mapper".into(), json!("agx_punchy"));
                }
                "neon_noir" | "night" => {
                    env_args.insert("sky_model".into(), json!("night_city_glow"));
                    env_args.insert("ambient_intensity".into(), json!(0.22));
                    env_args.insert("fog_density".into(), json!(0.018));
                    env_args.insert("tone_mapper".into(), json!("agx_punchy"));
                }
                "black_studio" | "dark" => {
                    env_args.insert("sky_model".into(), json!("black_studio"));
                    env_args.insert("ambient_intensity".into(), json!(0.08));
                    env_args.insert("tone_mapper".into(), json!("agx_punchy"));
                }
                other => {
                    env_args.insert("sky_model".into(), json!(other));
                }
            }
            if let Some(v) = stage.opt_num(99, &["elev", "elevation", "sun_elevation_deg"]) {
                env_args.insert("sun_elevation_deg".into(), json!(v));
            }
            if let Some(v) = stage.opt_num(99, &["azim", "azimuth", "sun_azimuth_deg"]) {
                env_args.insert("sun_azimuth_deg".into(), json!(v));
            }
            if let Some(v) = stage.opt_num(99, &["fog", "fog_density"]) {
                env_args.insert("fog_density".into(), json!(v));
            }
            if let Some(v) = stage.opt_num(99, &["exp", "exposure"]) {
                env_args.insert("exposure".into(), json!(v));
            }
            if let Some(v) = stage.opt_num(99, &["bloom", "bloom_intensity"]) {
                env_args.insert("bloom_intensity".into(), json!(v));
            }
            if let Some(v) = stage.opt_num(99, &["ambient", "ambient_intensity"]) {
                env_args.insert("ambient_intensity".into(), json!(v));
            }
            if let Some(v) = stage.opt_num(99, &["vignette"]) {
                env_args.insert("vignette".into(), json!(v));
            }
            if let Some(hdri) = stage.str_arg(99, &["hdri", "hdri_path"]) {
                env_args.insert("hdri_path".into(), json!(hdri));
            }
            call_json(shared, "cinema_set_environment", Value::Object(env_args))?;
            Ok(None)
        }
        "light" | "softbox" => {
            let name = stage
                .str_arg(0, &["name"])
                .unwrap_or_else(|| state.auto_name("Light"));
            let pos = stage.vec3_arg(1, &["pos", "position"], [-2.5, 3.2, 2.5]);
            let target = stage.vec3_arg(2, &["target", "at"], [0.0, 0.5, 0.0]);
            let size = stage.vec2_arg(3, &["size"], [2.4, 2.0]);
            let color = stage.vec3_arg(99, &["color", "col"], [1.0, 0.98, 0.95]);
            let intensity = stage.num(99, &["intensity", "power", "i"], 12.0);
            let spread = stage.num(99, &["spread", "spread_deg"], 120.0);
            let is_disk = stage.bool_arg(99, &["disk", "is_disk"], false);
            let visible = stage.bool_arg(99, &["visible", "visible_to_camera"], false);
            call_json(
                shared,
                "cinema_add_area_light",
                json!({
                    "name": name,
                    "is_disk": is_disk,
                    "position": pos,
                    "target": target,
                    "size": size,
                    "color": color,
                    "intensity": intensity,
                    "spread_deg": spread,
                    "visible_to_camera": visible
                }),
            )?;
            Ok(None)
        }
        "cam" | "camera" => {
            let pos = stage.vec3_arg(0, &["pos", "position"], [-2.6, 2.0, 3.4]);
            let target = stage.vec3_arg(1, &["target", "at"], [0.0, 0.5, 0.0]);
            let fov = stage.num(2, &["fov", "fov_y_deg"], 38.0);
            call_json(
                shared,
                "camera_update",
                json!({ "position": pos, "target": target, "fov_y_deg": fov }),
            )?;
            Ok(None)
        }
        "audit" => {
            let autofix = stage.bool_arg(0, &["autofix", "fix"], true);
            let res = if autofix {
                call_json(
                    shared,
                    "ai_autofix_scene",
                    json!({ "check_render_exposure": false }),
                )?
            } else {
                call_json(
                    shared,
                    "ai_audit_scene",
                    json!({ "check_render_exposure": false }),
                )?
            };
            state.audit_report = Some(res);
            Ok(None)
        }
        "orbit" => {
            let frames = stage.u32_arg(0, &["frames", "n"], 60).max(2);
            let fps = stage.num(1, &["fps"], 30.0).max(1.0);
            let angle_deg = stage.num(2, &["angle", "deg"], 90.0);
            let dur = (frames - 1) as f32 / fps;
            call_json(
                shared,
                "anim_configure",
                json!({ "fps": fps, "duration": dur, "looping": false }),
            )?;
            let (cam_id, start_pos, target) = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                let cam = eng.scene().active_camera();
                (cam.id.0, cam.position, cam.target)
            };
            let rel = start_pos - target;
            let rad_xz = rel.x.hypot(rel.z);
            let base_theta = rel.z.atan2(rel.x);
            let steps = 8u32;
            for k in 0..=steps {
                let frac = k as f32 / steps as f32;
                let th = base_theta + angle_deg.to_radians() * frac;
                let p = [
                    target.x + rad_xz * th.cos(),
                    start_pos.y,
                    target.z + rad_xz * th.sin(),
                    0.0,
                ];
                call_json(
                    shared,
                    "anim_add_keyframe",
                    json!({
                        "target": { "kind": "camera_position", "camera_id": cam_id },
                        "time": dur * frac,
                        "value": p,
                        "interpolation": "linear"
                    }),
                )?;
            }
            Ok(None)
        }
        "export" => {
            let path = stage
                .str_arg(0, &["path", "file", "out"])
                .ok_or_else(|| "export() requires output file path".to_string())?;
            let lower = path.to_ascii_lowercase();
            let res = if lower.ends_with(".barys") {
                call_json(shared, "scene_save", json!({ "path": path }))?
            } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                call_json(
                    shared,
                    "export_bary_web_html",
                    json!({ "path": path, "include_html": false }),
                )?
            } else if lower.ends_with(".bary.json") {
                call_json(shared, "export_bary_ir", json!({ "path": path }))?
            } else {
                call_json(shared, "io_export", json!({ "path": path }))?
            };
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            state.exports.push(json!({ "path": path, "bytes": bytes, "meta": res }));
            Ok(None)
        }
        "render" => {
            let path = stage
                .str_arg(0, &["path", "file", "out"])
                .ok_or_else(|| "render() requires output PNG path".to_string())?;
            let w = stage.u32_arg(1, &["w", "width"], 1280);
            let h = stage.u32_arg(2, &["h", "height"], 720);
            let spp = stage.u32_arg(3, &["spp", "samples"], 64);
            let bounces = stage.u32_arg(4, &["bounces", "max_bounces"], 8);
            let denoise = stage.bool_arg(99, &["denoise"], true);
            let aperture = stage.num(99, &["aperture", "dof"], 0.0);
            let focus = stage.num(99, &["focus", "focus_distance"], 4.0);
            let mode = stage
                .str_arg(99, &["mode"])
                .unwrap_or_else(|| "pathtrace".to_string());
            let res = if mode == "pbr" || mode == "quad" || mode == "cpu" {
                call_json(
                    shared,
                    "viewport_render",
                    json!({
                        "width": w,
                        "height": h,
                        "shading": "pbr",
                        "quad_view": mode == "quad",
                        "save_path": path,
                        "include_image": false
                    }),
                )?
            } else {
                call_json(
                    shared,
                    "pathtrace_render",
                    json!({
                        "width": w,
                        "height": h,
                        "samples": spp,
                        "max_bounces": bounces,
                        "denoise": denoise,
                        "aperture": aperture,
                        "focus_distance": focus,
                        "save_path": path,
                        "include_image": false
                    }),
                )?
            };
            state.renders.push(json!({ "path": path, "mode": mode, "result": res }));
            Ok(None)
        }
        "render_video" => {
            let dir = stage
                .str_arg(0, &["dir", "output_dir", "out"])
                .ok_or_else(|| "render_video() requires output directory".to_string())?;
            let frames = stage.u32_arg(1, &["frames", "n"], 60);
            let w = stage.u32_arg(2, &["w", "width"], 1280);
            let h = stage.u32_arg(3, &["h", "height"], 720);
            let spp = stage.u32_arg(4, &["spp", "samples"], 24);
            let bounces = stage.u32_arg(5, &["bounces", "max_bounces"], 6);
            let res = call_json(
                shared,
                "cinema_render_sequence",
                json!({
                    "output_dir": dir,
                    "frames": frames,
                    "width": w,
                    "height": h,
                    "samples": spp,
                    "max_bounces": bounces,
                    "temporal_reuse": true
                }),
            )?;
            state.renders.push(json!({ "output_dir": dir, "mode": "video_sequence", "result": res }));
            Ok(None)
        }
        other => Err(format!("unknown Bary-Pipe command '{other}'")),
    }
}

fn apply_pipe_modifier(
    shared: &SharedEngine,
    state: &mut ExecState,
    current: EntityId,
    stage: &CallExpr,
) -> Result<EntityId, String> {
    match stage.name.as_str() {
        "name" => {
            let new_name = stage
                .str_arg(0, &["name"])
                .ok_or_else(|| "name() requires a string".to_string())?;
            let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
            if let Some(ent) = eng.scene_mut().entities.get_mut(&current) {
                ent.name = new_name.clone();
                eng.scene_mut().bump_version();
            }
            state.vars.insert(new_name, current);
            Ok(current)
        }
        "pos" | "at" => {
            let p = stage.vec3_arg(0, &["pos", "p"], [0.0, 0.0, 0.0]);
            call_json(
                shared,
                "entity_transform",
                json!({ "entity_id": current.0, "translation": p }),
            )?;
            Ok(current)
        }
        "move" | "translate" => {
            let d = stage.vec3_arg(0, &["delta", "d"], [0.0, 0.0, 0.0]);
            let cur = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene()
                    .entities
                    .get(&current)
                    .map(|e| e.transform.translation.to_array())
                    .unwrap_or([0.0; 3])
            };
            call_json(
                shared,
                "entity_transform",
                json!({
                    "entity_id": current.0,
                    "translation": [cur[0] + d[0], cur[1] + d[1], cur[2] + d[2]]
                }),
            )?;
            Ok(current)
        }
        "rot" | "rotate" => {
            let r = stage.vec3_arg(0, &["deg", "rot"], [0.0, 0.0, 0.0]);
            call_json(
                shared,
                "entity_transform",
                json!({ "entity_id": current.0, "rotation_deg": r }),
            )?;
            Ok(current)
        }
        "scale" => {
            let s = if stage.pos.len() == 1
                && let Some(ExprVal::Num(u)) = stage.pos.first()
            {
                [*u as f32; 3]
            } else {
                stage.vec3_arg(0, &["s", "scale"], [1.0, 1.0, 1.0])
            };
            call_json(
                shared,
                "entity_transform",
                json!({ "entity_id": current.0, "scale": s }),
            )?;
            Ok(current)
        }
        "ground" => {
            let min_y = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene()
                    .world_aabb(current)
                    .map(|b| b.min.y)
                    .unwrap_or(0.0)
            };
            let cur = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                eng.scene()
                    .entities
                    .get(&current)
                    .map(|e| e.transform.translation.to_array())
                    .unwrap_or([0.0; 3])
            };
            let gap = stage.num(0, &["gap", "y"], 0.0);
            call_json(
                shared,
                "entity_transform",
                json!({
                    "entity_id": current.0,
                    "translation": [cur[0], cur[1] - min_y + gap, cur[2]]
                }),
            )?;
            Ok(current)
        }
        "place" => {
            let spec = stage
                .str_arg(0, &["on", "target", "at"])
                .ok_or_else(|| "place() requires on=\"$target.top\" (or .bottom/.center/.front/.back/.left/.right)".to_string())?;
            let (target_key, anchor) = match spec.rsplit_once('.') {
                Some((t, a)) => (t, a.to_ascii_lowercase()),
                None => (spec.as_str(), "top".to_string()),
            };
            let target_id = state.resolve_entity(shared, target_key)?;
            let gap = stage.num(99, &["gap", "offset"], 0.0);
            let dx = stage.num(99, &["dx"], 0.0);
            let dy = stage.num(99, &["dy"], 0.0);
            let dz = stage.num(99, &["dz"], 0.0);

            let (tb, sb, cur_pos) = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                let sc = eng.scene();
                let tb = sc
                    .world_aabb(target_id)
                    .ok_or_else(|| format!("target '{target_key}' has no bounding box"))?;
                let sb = sc
                    .world_aabb(current)
                    .ok_or_else(|| "entity has no bounding box".to_string())?;
                let cp = sc
                    .entities
                    .get(&current)
                    .map(|e| e.transform.translation)
                    .unwrap_or_default();
                (tb, sb, cp)
            };
            let tc = tb.center();
            let sc = sb.center();
            let mut delta = tc - sc;
            match anchor.as_str() {
                "top" => delta.y = (tb.max.y + gap) - sb.min.y,
                "bottom" => delta.y = (tb.min.y - gap) - sb.max.y,
                "front" => delta.z = (tb.max.z + gap) - sb.min.z,
                "back" => delta.z = (tb.min.z - gap) - sb.max.z,
                "right" => delta.x = (tb.max.x + gap) - sb.min.x,
                "left" => delta.x = (tb.min.x - gap) - sb.max.x,
                "center" => {}
                other => return Err(format!("unknown semantic anchor '.{other}'")),
            }
            let next_pos = [
                cur_pos.x + delta.x + dx,
                cur_pos.y + delta.y + dy,
                cur_pos.z + delta.z + dz,
            ];
            call_json(
                shared,
                "entity_transform",
                json!({ "entity_id": current.0, "translation": next_pos }),
            )?;
            Ok(current)
        }
        "cut" | "sub" | "diff" | "union" | "add" | "intersect" => {
            let op = match stage.name.as_str() {
                "cut" | "sub" | "diff" => "difference",
                "union" | "add" => "union",
                _ => "intersection",
            };
            let keep = stage.bool_arg(1, &["keep"], false);
            let (cutter_id, delete_after) = if let Some(ExprVal::Call(inline_call)) =
                stage.pos.first().or_else(|| stage.kw_val(&["cutter", "with"]))
            {
                let cid = run_creator(shared, state, inline_call, None)?
                    .ok_or_else(|| "inline CSG operand did not create an entity".to_string())?;
                (cid, true)
            } else {
                let key = stage
                    .str_arg(0, &["cutter", "with", "target"])
                    .ok_or_else(|| format!("{}() requires an entity/variable or inline primitive", stage.name))?;
                (state.resolve_entity(shared, &key)?, !keep)
            };
            call_json(
                shared,
                "mesh_boolean",
                json!({
                    "target_entity_id": current.0,
                    "cutter_entity_id": cutter_id.0,
                    "op": op,
                    "delete_cutter": delete_after
                }),
            )?;
            Ok(current)
        }
        "subdiv" | "smooth_subdiv" => {
            let levels = stage.u32_arg(0, &["levels", "n"], 1);
            call_json(
                shared,
                "mesh_subdivide",
                json!({ "entity_id": current.0, "levels": levels }),
            )?;
            Ok(current)
        }
        "weld" => {
            let eps = stage.num(0, &["eps", "tolerance"], 1e-4);
            call_json(
                shared,
                "mesh_cleanup",
                json!({ "entity_id": current.0, "weld_eps": eps, "recalc_normals": true }),
            )?;
            Ok(current)
        }
        "mat" | "material" => {
            let preset = stage.str_arg(0, &["preset", "name"]);
            let color = stage.kw_val(&["color", "col"]).and_then(expr_to_vec3);
            let rough = stage.opt_num(99, &["rough", "roughness"]);
            let metal = stage.opt_num(99, &["metal", "metallic"]);
            let ior = stage.opt_num(99, &["ior"]);
            let trans = stage.opt_num(99, &["trans", "transmission"]);
            let disp = stage.opt_num(99, &["disp", "dispersion"]);
            let clearcoat = stage.opt_num(99, &["clearcoat", "cc"]);
            let emit_col = stage.kw_val(&["emit", "emissive"]).and_then(expr_to_vec3);
            let emit_str = stage.opt_num(99, &["emit_strength", "emissive_strength"]);

            let has_overrides = color.is_some()
                || rough.is_some()
                || metal.is_some()
                || ior.is_some()
                || trans.is_some()
                || disp.is_some()
                || clearcoat.is_some()
                || emit_col.is_some()
                || emit_str.is_some();

            let mat_id = if !has_overrides
                && let Some(ref p) = preset
                && let Some(&cached) = state.mat_cache.get(p)
            {
                cached
            } else {
                let mname = preset
                    .clone()
                    .unwrap_or_else(|| state.auto_name("Material"));
                let mut margs = Map::new();
                margs.insert("name".into(), json!(mname));
                if let Some(ref p) = preset {
                    // Friendly shorthand aliases on top of all built-in cinema presets
                    match p.as_str() {
                        "rose_gold" => {
                            margs.insert("base_color".into(), json!([0.96, 0.67, 0.48, 1.0]));
                            margs.insert("metallic".into(), json!(1.0));
                            margs.insert("roughness".into(), json!(0.12));
                        }
                        "blued_steel" => {
                            margs.insert("base_color".into(), json!([0.08, 0.24, 0.86, 1.0]));
                            margs.insert("metallic".into(), json!(0.98));
                            margs.insert("roughness".into(), json!(0.09));
                            margs.insert("clearcoat".into(), json!(0.6));
                        }
                        "sapphire" => {
                            margs.insert("preset".into(), json!("crystal_glass"));
                            margs.insert("ior".into(), json!(1.42));
                            margs.insert("dispersion".into(), json!(0.022));
                        }
                        "ruby" => {
                            margs.insert("base_color".into(), json!([0.94, 0.08, 0.18, 1.0]));
                            margs.insert("roughness".into(), json!(0.03));
                            margs.insert("ior".into(), json!(1.77));
                            margs.insert("transmission".into(), json!(0.92));
                            margs.insert("dispersion".into(), json!(0.03));
                        }
                        "chrome" => {
                            margs.insert("base_color".into(), json!([0.95, 0.96, 0.98, 1.0]));
                            margs.insert("metallic".into(), json!(1.0));
                            margs.insert("roughness".into(), json!(0.04));
                        }
                        other => {
                            if let Some(hex_rgb) = parse_hex_rgb(other) {
                                margs.insert(
                                    "base_color".into(),
                                    json!([hex_rgb[0], hex_rgb[1], hex_rgb[2], 1.0]),
                                );
                            } else {
                                margs.insert("preset".into(), json!(other));
                            }
                        }
                    }
                }
                if let Some(c) = color {
                    margs.insert("base_color".into(), json!([c[0], c[1], c[2], 1.0]));
                }
                if let Some(v) = rough {
                    margs.insert("roughness".into(), json!(v));
                }
                if let Some(v) = metal {
                    margs.insert("metallic".into(), json!(v));
                }
                if let Some(v) = ior {
                    margs.insert("ior".into(), json!(v));
                }
                if let Some(v) = trans {
                    margs.insert("transmission".into(), json!(v));
                }
                if let Some(v) = disp {
                    margs.insert("dispersion".into(), json!(v));
                }
                if let Some(v) = clearcoat {
                    margs.insert("clearcoat".into(), json!(v));
                }
                let res = call_json(shared, "cinema_create_material", Value::Object(margs))?;
                let mid = res["material_id"]
                    .as_u64()
                    .ok_or_else(|| "failed to create material".to_string())?;
                if emit_col.is_some() || emit_str.is_some() {
                    let ec = emit_col.unwrap_or([1.0, 0.85, 0.6]);
                    let es = emit_str.unwrap_or(6.0);
                    call_json(
                        shared,
                        "material_update",
                        json!({ "material_id": mid, "emissive": ec, "emissive_strength": es }),
                    )?;
                }
                if !has_overrides
                    && let Some(p) = preset
                {
                    state.mat_cache.insert(p, mid);
                }
                mid
            };

            call_json(
                shared,
                "material_assign",
                json!({ "entity_id": current.0, "material_id": mat_id }),
            )?;
            Ok(current)
        }
        "array" => {
            let count = stage.u32_arg(0, &["count", "n"], 4).clamp(1, 256);
            let step = stage.vec3_arg(1, &["step", "delta"], [1.0, 0.0, 0.0]);
            let (base_t, base_r, base_s, mesh_id, mat_id, base_name) = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                let e = eng
                    .scene()
                    .entities
                    .get(&current)
                    .ok_or_else(|| "array target entity missing".to_string())?;
                (
                    e.transform.translation,
                    e.transform.rotation,
                    e.transform.scale,
                    e.mesh_id,
                    e.material_id,
                    e.name.clone(),
                )
            };
            let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
            for k in 1..count {
                let nid = eng.scene_mut().alloc_entity_id();
                let mut tr = bary_math::Transform::IDENTITY;
                tr.translation = base_t
                    + bary_math::Vec3::new(
                        step[0] * k as f32,
                        step[1] * k as f32,
                        step[2] * k as f32,
                    );
                tr.rotation = base_r;
                tr.scale = base_s;
                eng.scene_mut().entities.insert(
                    nid,
                    bary_scene::Entity {
                        id: nid,
                        name: format!("{base_name}_{k}"),
                        parent: None,
                        transform: tr,
                        mesh_id,
                        material_id: mat_id,
                        primitive: None,
                        geo_node_graph: None,
                        rig: None,
                        rigid_body: None,
                        cloth: None,
                        visible: true,
                        locked: false,
                        tags: vec!["bary_pipe".to_string()],
                        metadata: Default::default(),
                    },
                );
            }
            eng.scene_mut().bump_version();
            Ok(current)
        }
        "radial" => {
            let count = stage.u32_arg(0, &["count", "n"], 12).clamp(1, 256);
            let radius = stage.num(1, &["r", "radius"], 1.0);
            let rot_align = stage.bool_arg(2, &["rotate", "align"], true);
            let (base_t, base_s, mesh_id, mat_id, base_name) = {
                let eng = shared.engine.lock().map_err(|e| e.to_string())?;
                let e = eng
                    .scene()
                    .entities
                    .get(&current)
                    .ok_or_else(|| "radial target entity missing".to_string())?;
                (
                    e.transform.translation,
                    e.transform.scale,
                    e.mesh_id,
                    e.material_id,
                    e.name.clone(),
                )
            };
            let mut eng = shared.engine.lock().map_err(|e| e.to_string())?;
            // Move item 0 onto the ring
            if let Some(e0) = eng.scene_mut().entities.get_mut(&current) {
                e0.transform.translation =
                    bary_math::Vec3::new(base_t.x + radius, base_t.y, base_t.z);
            }
            for k in 1..count {
                let theta = (k as f32 / count as f32) * std::f32::consts::TAU;
                let nid = eng.scene_mut().alloc_entity_id();
                let mut tr = bary_math::Transform::IDENTITY;
                tr.translation = bary_math::Vec3::new(
                    base_t.x + radius * theta.cos(),
                    base_t.y,
                    base_t.z + radius * theta.sin(),
                );
                if rot_align {
                    tr.rotation = bary_math::Quat::from_rotation_y(-theta);
                }
                tr.scale = base_s;
                eng.scene_mut().entities.insert(
                    nid,
                    bary_scene::Entity {
                        id: nid,
                        name: format!("{base_name}_{k}"),
                        parent: None,
                        transform: tr,
                        mesh_id,
                        material_id: mat_id,
                        primitive: None,
                        geo_node_graph: None,
                        rig: None,
                        rigid_body: None,
                        cloth: None,
                        visible: true,
                        locked: false,
                        tags: vec!["bary_pipe".to_string()],
                        metadata: Default::default(),
                    },
                );
            }
            eng.scene_mut().bump_version();
            Ok(current)
        }
        "export" | "render" | "audit" | "orbit" | "render_video" => {
            run_creator(shared, state, stage, None)?;
            Ok(current)
        }
        other => Err(format!("unknown pipe modifier '| {other}(...)'")),
    }
}

/// Execute a `Bary-Pipe` declarative script against `shared` and return a structured JSON summary.
pub fn execute_bary_pipe(shared: &SharedEngine, script: &str) -> Result<Value, String> {
    let t0 = Instant::now();
    let toks = tokenize(script)?;
    let mut parser = Parser { toks, pos: 0 };
    let stmts = parser.parse_program()?;
    let mut state = ExecState::new();
    let mut last_entity: Option<EntityId> = None;

    for stmt in &stmts {
        let Some(first) = stmt.chain.first() else {
            continue;
        };
        let mut cur = run_creator(shared, &mut state, first, stmt.bind.as_deref())?;
        if cur.is_none() && stmt.chain.len() > 1 {
            cur = last_entity;
        }
        for mod_stage in stmt.chain.iter().skip(1) {
            let eid = cur.ok_or_else(|| {
                format!(
                    "modifier '| {}()' requires an active entity from the left side of '|'",
                    mod_stage.name
                )
            })?;
            cur = Some(apply_pipe_modifier(shared, &mut state, eid, mod_stage)?);
        }
        if let Some(eid) = cur {
            last_entity = Some(eid);
            if let Some(ref b) = stmt.bind {
                state.vars.insert(b.clone(), eid);
            }
        }
    }

    let (entities, vertices, triangles) = {
        let eng = shared.engine.lock().map_err(|e| e.to_string())?;
        let sc = eng.scene();
        (sc.entities.len(), sc.total_vertices(), sc.total_triangles())
    };
    shared.notify_changed();

    let bindings: Map<String, Value> = state
        .vars
        .into_iter()
        .map(|(k, v)| (k, json!(v.0)))
        .collect();

    Ok(json!({
        "ok": true,
        "statements_executed": stmts.len(),
        "elapsed_ms": (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        "entities": entities,
        "vertices": vertices,
        "triangles": triangles,
        "bindings": bindings,
        "audit": state.audit_report,
        "exports": state.exports,
        "renders": state.renders,
    }))
}
