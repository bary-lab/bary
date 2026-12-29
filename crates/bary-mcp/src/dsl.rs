//! `Bary-Pipe` v2.1 — Declarative AI-Native 3D Modeling, Parametric CAD, Cinema Lighting & Rendering Pipe DSL.
//!
//! Lets LLMs (Claude Code, Cursor, Codex) and developers author complete parametric CAD parts,
//! inline piped CSG booleans, Half-Edge bevels/shells/extrusions, architectural scenes,
//! studio lighting, 60-frame camera orbits, deterministic audits, and multi-format exports
//! (`STL`, `3MF`, `SVG`, `GLB`, `OBJ`, `USD`, `HTML`, `PNG`) in one compact script via
//! `bary run` / `bary eval` / `bary-lite` or the `bary_run` MCP tool.

use crate::audit::{AutofixOptions, run_scene_audit, run_scene_autofix};
use crate::state::SharedEngine;
use crate::tools;
use bary_command::{Command, CommandResult, CommandSource};
use bary_geo::{BooleanOp, CinemaAssetSpec, PrimitiveSpec};
use bary_math::Vec3;
use bary_scene::{
    AlphaMode, CameraId, EntityId, InterpolationMode, MaterialId, SkyModel, ToneMapper,
    TrackTarget,
};
use serde_json::{Map, Value};

#[inline(never)]
fn dsl_obj(pairs: &[(&str, Value)]) -> Value {
    let mut m = Map::with_capacity(pairs.len());
    for (k, v) in pairs {
        m.insert((*k).into(), v.clone());
    }
    Value::Object(m)
}
use std::path::Path;
use std::time::Instant;

#[inline(never)]
fn lock_eng(shared: &SharedEngine) -> Result<std::sync::MutexGuard<'_, bary_command::CommandEngine>, String> {
    shared.engine.lock().map_err(|_| "scene lock poisoned".to_string())
}

#[inline(never)]
fn not_found_err(id: EntityId) -> bary_command::CommandError {
    bary_command::CommandError::Scene(bary_scene::SceneError::EntityNotFound(id))
}

#[inline(never)]
fn exec_cmd(shared: &SharedEngine, cmd: Command) -> Result<CommandResult, String> {
    let res = {
        let mut eng = lock_eng(shared)?;
        eng.execute(cmd, CommandSource::Script)
            .map_err(|e| e.to_string())?
    };
    shared.notify_changed();
    Ok(res)
}

#[inline(never)]
fn xform_entity(
    shared: &SharedEngine,
    entity_id: EntityId,
    translation: Option<[f32; 3]>,
    rotation_deg: Option<[f32; 3]>,
    scale: Option<[f32; 3]>,
    relative: bool,
) -> Result<EntityId, String> {
    exec_cmd(
        shared,
        Command::TransformEntity {
            entity_id,
            translation,
            rotation_deg,
            scale,
            relative,
        },
    )?;
    Ok(entity_id)
}

#[inline(never)]
fn create_prim(shared: &SharedEngine, name: String, primitive: PrimitiveSpec) -> Result<Option<EntityId>, String> {
    let res = exec_cmd(
        shared,
        Command::CreatePrimitive {
            name,
            primitive,
            translation: [0.0; 3],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: None,
            parent: None,
            tags: Vec::new(),
            metadata: Value::Null,
        },
    )?;
    Ok(res.entity_id)
}

#[inline(never)]
fn create_asset(shared: &SharedEngine, name: String, asset: CinemaAssetSpec) -> Result<Option<EntityId>, String> {
    let res = exec_cmd(
        shared,
        Command::CreateCinemaAsset {
            name,
            asset,
            translation: [0.0; 3],
            rotation_deg: [0.0; 3],
            scale: [1.0; 3],
            material_id: None,
            parent: None,
            tags: Vec::new(),
        },
    )?;
    Ok(res.entity_id)
}

/// Execution options controlling whether renders and disk exports are performed.
#[derive(Debug, Clone, Copy, Default)]
pub struct PipeOptions {
    /// Skip `render()` and `render_video()` commands (used by zero-GPU `bary eval`).
    pub skip_renders: bool,
    /// Skip `export()` disk writes (used by dry-run `bary eval`).
    pub skip_exports: bool,
}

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
    Plus,
    Minus,
    Star,
    Slash,
    Semi,
    Newline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone)]
enum ExprVal {
    Num(f64),
    Str(String),
    Bool(bool),
    Var(String),
    List(Vec<ExprVal>),
    Chain(Vec<CallExpr>),
    UnaryNeg(Box<ExprVal>),
    BinOp(BinOp, Box<ExprVal>, Box<ExprVal>),
}

#[derive(Debug, Clone)]
struct CallExpr {
    name: String,
    pos: Vec<ExprVal>,
    kw: Vec<(String, ExprVal)>,
}

#[derive(Debug, Clone)]
enum Statement {
    BindExpr { name: String, expr: ExprVal },
    Pipe { bind: Option<String>, chain: Vec<CallExpr> },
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
        if c == '+' {
            out.push(Token::Plus);
            i += 1;
            continue;
        }
        if c == '-' {
            out.push(Token::Minus);
            i += 1;
            continue;
        }
        if c == '*' {
            out.push(Token::Star);
            i += 1;
            continue;
        }
        if c == '/' {
            out.push(Token::Slash);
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
                && ((bytes[i] as char).is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || bytes[i] == b'.')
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
            || (c == '.' && i + 1 < n && (bytes[i + 1] as char).is_ascii_digit())
        {
            let start = i;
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

    // Collapse newlines immediately before a leading `|` so multiline pipe chains work naturally.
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
            if let (Some(Token::Var(v)), Some(Token::Eq)) =
                (self.peek().cloned(), self.peek_at(1))
            {
                self.pos += 2;
                let is_pipe_rhs = matches!(self.peek(), Some(Token::Ident(_)))
                    || (matches!(self.peek(), Some(Token::Var(_)))
                        && matches!(self.peek_at(1), Some(Token::Pipe)));
                if is_pipe_rhs {
                    let chain = self.parse_pipe_chain()?;
                    stmts.push(Statement::Pipe {
                        bind: Some(v),
                        chain,
                    });
                } else {
                    let expr = self.parse_expr()?;
                    stmts.push(Statement::BindExpr { name: v, expr });
                }
            } else {
                let chain = self.parse_pipe_chain()?;
                stmts.push(Statement::Pipe { bind: None, chain });
            }
            self.skip_seps();
        }
        Ok(stmts)
    }

    fn parse_pipe_chain(&mut self) -> Result<Vec<CallExpr>, String> {
        let mut chain = Vec::new();
        chain.push(self.parse_stage()?);
        while matches!(self.peek(), Some(Token::Pipe)) {
            self.pos += 1;
            chain.push(self.parse_stage()?);
        }
        Ok(chain)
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
                let val = self.parse_expr()?;
                kw.push((k, val));
            } else {
                pos.push(self.parse_expr()?);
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

    fn parse_expr(&mut self) -> Result<ExprVal, String> {
        self.parse_add()
    }

    fn parse_add(&mut self) -> Result<ExprVal, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => BinOp::Add,
                Some(Token::Minus) => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul()?;
            lhs = ExprVal::BinOp(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<ExprVal, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => BinOp::Mul,
                Some(Token::Slash) => BinOp::Div,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_unary()?;
            lhs = ExprVal::BinOp(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<ExprVal, String> {
        match self.peek() {
            Some(Token::Minus) => {
                self.pos += 1;
                let inner = self.parse_unary()?;
                Ok(ExprVal::UnaryNeg(Box::new(inner)))
            }
            Some(Token::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<ExprVal, String> {
        match self.next() {
            Some(Token::Num(n)) => Ok(ExprVal::Num(n)),
            Some(Token::Str(s)) => Ok(ExprVal::Str(s)),
            Some(Token::Bool(b)) => Ok(ExprVal::Bool(b)),
            Some(Token::Var(v)) => {
                if matches!(self.peek(), Some(Token::Pipe)) {
                    let mut chain = vec![CallExpr {
                        name: "__ref".to_string(),
                        pos: vec![ExprVal::Var(v)],
                        kw: Vec::new(),
                    }];
                    while matches!(self.peek(), Some(Token::Pipe)) {
                        self.pos += 1;
                        chain.push(self.parse_stage()?);
                    }
                    Ok(ExprVal::Chain(chain))
                } else {
                    Ok(ExprVal::Var(v))
                }
            }
            Some(Token::LParen) => {
                let inner = self.parse_expr()?;
                match self.next() {
                    Some(Token::RParen) => Ok(inner),
                    other => Err(format!("expected ')' in expression, got {other:?}")),
                }
            }
            Some(Token::Ident(id)) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    let mut chain = vec![self.parse_call_args(id)?];
                    while matches!(self.peek(), Some(Token::Pipe)) {
                        self.pos += 1;
                        chain.push(self.parse_stage()?);
                    }
                    Ok(ExprVal::Chain(chain))
                } else {
                    Ok(ExprVal::Str(id))
                }
            }
            Some(Token::LBracket) => {
                let mut items = Vec::new();
                while !matches!(self.peek(), Some(Token::RBracket) | None) {
                    items.push(self.parse_expr()?);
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
            other => Err(format!("unexpected token in expression: {other:?}")),
        }
    }
}

// ============================================================================
// Runtime Scalar Values & Expression Evaluation
// ============================================================================

#[derive(Debug, Clone)]
enum ScalarVal {
    Num(f64),
    Str(String),
    Bool(bool),
    List(Vec<ScalarVal>),
}

impl ScalarVal {
    fn as_f64(&self) -> Option<f64> {
        match self {
            ScalarVal::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn to_json(&self) -> Value {
        match self {
            ScalarVal::Num(n) => Value::from(*n),
            ScalarVal::Str(s) => Value::String(s.clone()),
            ScalarVal::Bool(b) => Value::Bool(*b),
            ScalarVal::List(items) => Value::Array(items.iter().map(|i| i.to_json()).collect()),
        }
    }
}

fn eval_scalar(state: &ExecState, expr: &ExprVal) -> Result<Option<ScalarVal>, String> {
    match expr {
        ExprVal::Num(n) => Ok(Some(ScalarVal::Num(*n))),
        ExprVal::Str(s) => Ok(Some(ScalarVal::Str(s.clone()))),
        ExprVal::Bool(b) => Ok(Some(ScalarVal::Bool(*b))),
        ExprVal::Var(v) => {
            if let Some(val) = state.scalars.get(v) {
                Ok(Some(val.clone()))
            } else {
                Ok(None)
            }
        }
        ExprVal::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(v) = eval_scalar(state, item)? else {
                    return Ok(None);
                };
                out.push(v);
            }
            Ok(Some(ScalarVal::List(out)))
        }
        ExprVal::UnaryNeg(inner) => {
            let Some(ScalarVal::Num(n)) = eval_scalar(state, inner)? else {
                return Err("unary '-' requires a numeric expression".to_string());
            };
            Ok(Some(ScalarVal::Num(-n)))
        }
        ExprVal::BinOp(op, lhs, rhs) => {
            let Some(ScalarVal::Num(a)) = eval_scalar(state, lhs)? else {
                return Err("arithmetic operator requires numeric left operand".to_string());
            };
            let Some(ScalarVal::Num(b)) = eval_scalar(state, rhs)? else {
                return Err("arithmetic operator requires numeric right operand".to_string());
            };
            let res = match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => {
                    if b.abs() <= 1e-12 {
                        return Err("division by zero in Bary-Pipe expression".to_string());
                    }
                    a / b
                }
            };
            if !res.is_finite() {
                return Err("non-finite arithmetic result in Bary-Pipe expression".to_string());
            }
            Ok(Some(ScalarVal::Num(res)))
        }
        ExprVal::Chain(_) => Ok(None),
    }
}

impl CallExpr {
    #[inline(never)]
    fn kw_val(&self, keys: &str) -> Option<&ExprVal> {
        if keys.is_empty() {
            return None;
        }
        for k in keys.split('|') {
            if let Some((_, v)) = self.kw.iter().find(|(n, _)| n == k) {
                return Some(v);
            }
        }
        None
    }

    #[inline(never)]
    fn kn(&self, state: &ExecState, keys: &str) -> Option<f32> {
        self.opt_num(state, usize::MAX, keys)
    }

    #[inline(never)]
    fn kv3(&self, state: &ExecState, keys: &str) -> Option<[f32; 3]> {
        self.kw_val(keys).and_then(|e| expr_to_vec3(state, e))
    }

    #[inline(never)]
    fn opt_num(&self, state: &ExecState, idx: usize, keys: &str) -> Option<f32> {
        let expr = self.kw_val(keys).or_else(|| self.pos.get(idx))?;
        eval_scalar(state, expr)
            .ok()
            .flatten()
            .and_then(|v| v.as_f64())
            .map(|n| n as f32)
    }

    #[inline(never)]
    fn num(&self, state: &ExecState, idx: usize, keys: &str, default: f32) -> f32 {
        self.opt_num(state, idx, keys).unwrap_or(default)
    }

    #[inline(never)]
    fn u32_arg(&self, state: &ExecState, idx: usize, keys: &str, default: u32) -> u32 {
        self.num(state, idx, keys, default as f32).max(0.0).round() as u32
    }

    #[inline(never)]
    fn bool_arg(&self, state: &ExecState, idx: usize, keys: &str, default: bool) -> bool {
        let Some(expr) = self.kw_val(keys).or_else(|| self.pos.get(idx)) else {
            return default;
        };
        match eval_scalar(state, expr).ok().flatten() {
            Some(ScalarVal::Bool(b)) => b,
            _ => default,
        }
    }

    #[inline(never)]
    fn str_arg(&self, state: &ExecState, idx: usize, keys: &str) -> Option<String> {
        let expr = self.kw_val(keys).or_else(|| self.pos.get(idx))?;
        match expr {
            ExprVal::Str(s) => Some(s.clone()),
            ExprVal::Var(v) => {
                if let Some(ScalarVal::Str(s)) = state.scalars.get(v) {
                    Some(s.clone())
                } else {
                    Some(format!("${v}"))
                }
            }
            _ => match eval_scalar(state, expr).ok().flatten() {
                Some(ScalarVal::Str(s)) => Some(s),
                _ => None,
            },
        }
    }

    #[inline(never)]
    fn vec3_arg(&self, state: &ExecState, idx: usize, keys: &str, default: [f32; 3]) -> [f32; 3] {
        if let Some(expr) = self.kw_val(keys).or_else(|| self.pos.get(idx))
            && let Some(arr) = expr_to_vec3(state, expr)
        {
            return arr;
        }
        if self.pos.len() >= idx + 3
            && let (Some(x), Some(y), Some(z)) = (
                self.opt_num(state, idx, ""),
                self.opt_num(state, idx + 1, ""),
                self.opt_num(state, idx + 2, ""),
            )
        {
            return [x, y, z];
        }
        default
    }

    #[inline(never)]
    fn vec2_arg(&self, state: &ExecState, idx: usize, keys: &str, default: [f32; 2]) -> [f32; 2] {
        if let Some(expr) = self.kw_val(keys).or_else(|| self.pos.get(idx))
            && let Some(ScalarVal::List(items)) = eval_scalar(state, expr).ok().flatten()
            && items.len() >= 2
            && let (Some(a), Some(b)) = (items[0].as_f64(), items[1].as_f64())
        {
            return [a as f32, b as f32];
        }
        default
    }
}

fn expr_to_vec3(state: &ExecState, v: &ExprVal) -> Option<[f32; 3]> {
    match eval_scalar(state, v).ok().flatten()? {
        ScalarVal::List(items) if items.len() >= 3 => {
            Some([
                items[0].as_f64()? as f32,
                items[1].as_f64()? as f32,
                items[2].as_f64()? as f32,
            ])
        }
        ScalarVal::Str(hex) => parse_hex_rgb(&hex),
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

fn expr_to_profile2(state: &ExecState, v: &ExprVal) -> Option<Vec<[f32; 2]>> {
    let ScalarVal::List(rows) = eval_scalar(state, v).ok().flatten()? else {
        return None;
    };
    let mut pts = Vec::with_capacity(rows.len());
    for row in rows {
        if let ScalarVal::List(pair) = row
            && pair.len() >= 2
            && let (Some(r), Some(y)) = (pair[0].as_f64(), pair[1].as_f64())
        {
            pts.push([r as f32, y as f32]);
        }
    }
    if pts.len() >= 2 { Some(pts) } else { None }
}

fn expr_to_stations3(state: &ExecState, v: &ExprVal) -> Option<Vec<Vec<[f32; 3]>>> {
    let ScalarVal::List(stations_raw) = eval_scalar(state, v).ok().flatten()? else {
        return None;
    };
    let mut stations = Vec::with_capacity(stations_raw.len());
    for st in stations_raw {
        let ScalarVal::List(ring_raw) = st else {
            return None;
        };
        let mut ring = Vec::with_capacity(ring_raw.len());
        for pt in ring_raw {
            if let ScalarVal::List(coords) = pt
                && coords.len() >= 3
                && let (Some(x), Some(y), Some(z)) =
                    (coords[0].as_f64(), coords[1].as_f64(), coords[2].as_f64())
            {
                ring.push([x as f32, y as f32, z as f32]);
            }
        }
        if ring.len() >= 3 {
            stations.push(ring);
        }
    }
    if stations.len() >= 2 {
        Some(stations)
    } else {
        None
    }
}

fn expr_to_path3(state: &ExecState, expr: &ExprVal) -> Option<Vec<[f32; 3]>> {
    let ExprVal::List(items) = expr else {
        return None;
    };
    let mut pts = Vec::with_capacity(items.len());
    for item in items {
        if let Some(p) = expr_to_vec3(state, item) {
            pts.push(p);
        }
    }
    if pts.len() >= 2 { Some(pts) } else { None }
}

fn face_selector_to_normal(state: &ExecState, stage: &CallExpr, idx: usize) -> Option<[f32; 3]> {
    if let Some(expr) = stage
        .kw_val("face|dir|normal|side")
        .or_else(|| stage.pos.get(idx))
    {
        if let Some(v) = expr_to_vec3(state, expr) {
            return Some(v);
        }
        if let Some(s) = match expr {
            ExprVal::Str(s) => Some(s.as_str()),
            _ => None,
        } {
            return match s.to_ascii_lowercase().as_str() {
                "top" | "+y" | "up" => Some([0.0, 1.0, 0.0]),
                "bottom" | "-y" | "down" => Some([0.0, -1.0, 0.0]),
                "front" | "+z" => Some([0.0, 0.0, 1.0]),
                "back" | "-z" => Some([0.0, 0.0, -1.0]),
                "right" | "+x" => Some([1.0, 0.0, 0.0]),
                "left" | "-x" => Some([-1.0, 0.0, 0.0]),
                _ => None,
            };
        }
    }
    None
}

// ============================================================================
// Bary-Pipe Executor
// ============================================================================

/// Lightweight string-keyed map backed by a flat `Vec` (faster than SipHash `HashMap`
/// for typical DSL variable tables and avoids 4 separate SwissTable monomorphizations).
struct StrMap<V>(Vec<(String, V)>);

impl<V> StrMap<V> {
    fn new() -> Self {
        Self(Vec::new())
    }
    fn get(&self, key: &str) -> Option<&V> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn insert(&mut self, key: String, val: V) {
        if let Some(slot) = self.0.iter_mut().find(|(k, _)| k == &key) {
            slot.1 = val;
        } else {
            self.0.push((key, val));
        }
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

impl<V> IntoIterator for StrMap<V> {
    type Item = (String, V);
    type IntoIter = std::vec::IntoIter<(String, V)>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

struct ExecState {
    vars: StrMap<EntityId>,
    groups: StrMap<Vec<EntityId>>,
    created_group: Vec<EntityId>,
    scalars: StrMap<ScalarVal>,
    mat_cache: StrMap<u64>,
    exports: Vec<Value>,
    renders: Vec<Value>,
    audit_report: Option<Value>,
    eval_report: Option<Value>,
    next_auto_idx: u32,
    opts: PipeOptions,
}

impl ExecState {
    fn new(opts: PipeOptions) -> Self {
        Self {
            vars: StrMap::new(),
            groups: StrMap::new(),
            created_group: Vec::new(),
            scalars: StrMap::new(),
            mat_cache: StrMap::new(),
            exports: Vec::new(),
            renders: Vec::new(),
            audit_report: None,
            eval_report: None,
            next_auto_idx: 1,
            opts,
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
        let eng = lock_eng(shared)?;
        for (&id, ent) in &eng.scene().entities {
            if ent.name.eq_ignore_ascii_case(clean) {
                return Ok(id);
            }
        }
        Err(format!("unknown entity or variable '{key}'"))
    }

    fn resolve_group(&self, shared: &SharedEngine, key: &str) -> Result<Vec<EntityId>, String> {
        let clean = key.strip_prefix('$').unwrap_or(key);
        if let Some(g) = self.groups.get(clean)
            && !g.is_empty()
        {
            return Ok(g.clone());
        }
        Ok(vec![self.resolve_entity(shared, key)?])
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
    Ok(serde_json::from_str(text).unwrap_or_else(|_| dsl_obj(&[("raw", Value::from(text))])))
}

fn run_inline_chain_group(
    shared: &SharedEngine,
    state: &mut ExecState,
    chain: &[CallExpr],
) -> Result<Vec<EntityId>, String> {
    let first = chain
        .first()
        .ok_or_else(|| "empty inline pipe chain".to_string())?;
    let mut group = if first.name == "__ref"
        && let Some(ExprVal::Var(v)) = first.pos.first()
    {
        state.resolve_group(shared, v)?
    } else {
        state.created_group.clear();
        let first_id = run_creator(shared, state, first, None)?
            .ok_or_else(|| format!("inline operand '{}()' did not create an entity", first.name))?;
        let mut g = std::mem::take(&mut state.created_group);
        if g.is_empty() {
            g.push(first_id);
        }
        g
    };
    for mod_stage in chain.iter().skip(1) {
        group = apply_pipe_group(shared, state, group, mod_stage)?;
    }
    Ok(group)
}

#[inline(never)]
fn resolve_creator_name(name_opt: &Option<String>, st: &mut ExecState, pfx: &str) -> String {
    name_opt.clone().unwrap_or_else(|| st.auto_name(pfx))
}

fn run_creator(
    shared: &SharedEngine,
    state: &mut ExecState,
    stage: &CallExpr,
    preferred_name: Option<&str>,
) -> Result<Option<EntityId>, String> {
    let name_opt = stage
        .str_arg(state, 99, "name")
        .or_else(|| preferred_name.map(String::from));
    let make_name = |st: &mut ExecState, pfx: &str| resolve_creator_name(&name_opt, st, pfx);

    match stage.name.as_str() {
        "__ref" => {
            if let Some(ExprVal::Var(v)) = stage.pos.first() {
                return Ok(Some(state.resolve_entity(shared, v)?));
            }
            Err("invalid variable reference".to_string())
        }
        "clear" | "reset" => {
            let reset_studio = stage.bool_arg(state, 0, "studio|reset_studio", false);
            exec_cmd(shared, Command::ClearScene { reset_studio })?;
            state.vars.clear();
            state.groups.clear();
            state.mat_cache.clear();
            Ok(None)
        }
        "box" | "cube" => {
            let (w, h, d) = if stage.name == "cube" && stage.pos.len() == 1 {
                let s = stage.num(state, 0, "size|s", 1.0);
                (s, s, s)
            } else {
                (
                    stage.num(state, 0, "w|width", 1.0),
                    stage.num(state, 1, "h|height", 1.0),
                    stage.num(state, 2, "d|depth", 1.0),
                )
            };
            create_prim(shared, make_name(state, "Box"), PrimitiveSpec::Cube { size: [w, h, d] })
        }
        "bevel_box" | "rbox" => {
            let w = stage.num(state, 0, "w|width", 1.0);
            let h = stage.num(state, 1, "h|height", 1.0);
            let d = stage.num(state, 2, "d|depth", 1.0);
            let r = stage.num(state, 3, "r|bevel|radius", 0.03);
            let segs = stage.u32_arg(state, 4, "segs|segments", 3);
            create_asset(
                shared,
                make_name(state, "BevelBox"),
                CinemaAssetSpec::BeveledBox {
                    size: [w, h, d],
                    bevel: r,
                    segments: segs,
                },
            )
        }
        "sphere" => {
            let r = stage.num(state, 0, "r|radius", 0.5);
            let segs = stage.u32_arg(state, 1, "segs|segments", 32);
            let rings = stage.u32_arg(state, 2, "rings", 16);
            create_prim(
                shared,
                make_name(state, "Sphere"),
                PrimitiveSpec::UvSphere {
                    radius: r,
                    segments: segs,
                    rings,
                },
            )
        }
        "icosphere" | "ico" => {
            let r = stage.num(state, 0, "r|radius", 0.5);
            let subdiv = stage.u32_arg(state, 1, "subdiv|subdivisions", 2);
            create_prim(
                shared,
                make_name(state, "IcoSphere"),
                PrimitiveSpec::IcoSphere {
                    radius: r,
                    subdivisions: subdiv,
                },
            )
        }
        "capsule" => {
            let r = stage.num(state, 0, "r|radius", 0.35);
            let h = stage.num(state, 1, "h|height", 1.2);
            let segs = stage.u32_arg(state, 2, "segs|segments", 28);
            let rings = stage.u32_arg(state, 3, "rings", 8);
            create_prim(
                shared,
                make_name(state, "Capsule"),
                PrimitiveSpec::Capsule {
                    radius: r,
                    height: h,
                    segments: segs,
                    rings,
                },
            )
        }
        "cylinder" | "cyl" => {
            let r = stage.num(state, 0, "r|radius", 0.5);
            let h = stage.num(state, 1, "h|height", 1.0);
            let segs = stage.u32_arg(state, 2, "segs|segments", 36);
            create_prim(
                shared,
                make_name(state, "Cylinder"),
                PrimitiveSpec::Cylinder {
                    radius: r,
                    height: h,
                    segments: segs,
                },
            )
        }
        "cone" => {
            let r = stage.num(state, 0, "r|radius", 0.5);
            let h = stage.num(state, 1, "h|height", 1.0);
            let segs = stage.u32_arg(state, 2, "segs|segments", 36);
            create_prim(
                shared,
                make_name(state, "Cone"),
                PrimitiveSpec::Cone {
                    radius: r,
                    height: h,
                    segments: segs,
                },
            )
        }
        "torus" => {
            let major = stage.num(state, 0, "R|major|major_radius", 0.6);
            let minor = stage.num(state, 1, "r|minor|minor_radius", 0.18);
            create_prim(
                shared,
                make_name(state, "Torus"),
                PrimitiveSpec::Torus {
                    major_radius: major,
                    minor_radius: minor,
                    major_segments: 48,
                    minor_segments: 24,
                },
            )
        }
        "plane" => {
            let w = stage.num(state, 0, "w|width", 8.0);
            let d = stage.num(state, 1, "d|depth", 8.0);
            create_prim(
                shared,
                make_name(state, "Plane"),
                PrimitiveSpec::Plane {
                    width: w,
                    depth: d,
                    subdivisions_x: 1,
                    subdivisions_z: 1,
                },
            )
        }
        "lathe" | "revolve" => {
            let profile = stage
                .kw_val("profile|pts")
                .or_else(|| stage.pos.first())
                .and_then(|v| expr_to_profile2(state, v))
                .ok_or_else(|| "lathe() requires profile=[[r0,y0],[r1,y1],...]".to_string())?;
            let segs = stage.u32_arg(state, 1, "segs|segments", 64);
            let flutes = stage.u32_arg(state, 2, "flutes|flute_count", 0);
            let amp = stage.num(state, 3, "amp|flute_amp", 0.0);
            let y_min = stage.num(state, 4, "y_min|flute_y_min", -1e6);
            let y_max = stage.num(state, 5, "y_max|flute_y_max", 1e6);
            let cap = stage.bool_arg(state, 6, "cap|cap_ends", true);
            create_asset(
                shared,
                make_name(state, "Lathe"),
                CinemaAssetSpec::Lathe {
                    profile,
                    segments: segs,
                    flute_count: flutes,
                    flute_amp: amp,
                    flute_y_min: y_min,
                    flute_y_max: y_max,
                    cap_ends: cap,
                },
            )
        }
        "loft" => {
            let stations = stage
                .kw_val("stations|sections")
                .or_else(|| stage.pos.first())
                .and_then(|v| expr_to_stations3(state, v))
                .ok_or_else(|| "loft() requires stations=[[[x,y,z],...], ...]".to_string())?;
            let subdiv_u = stage.u32_arg(state, 1, "subdiv_u|su", 2);
            let subdiv_v = stage.u32_arg(state, 2, "subdiv_v|sv", 2);
            let closed = stage.bool_arg(state, 3, "closed|closed_loop", true);
            let cap = stage.bool_arg(state, 4, "cap|cap_ends", true);
            create_asset(
                shared,
                make_name(state, "Loft"),
                CinemaAssetSpec::SplineLoft {
                    stations,
                    subdiv_u,
                    subdiv_v,
                    closed_loop: closed,
                    cap_ends: cap,
                },
            )
        }
        "tube" | "pipe" => {
            let path = stage
                .kw_val("path|pts|points")
                .or_else(|| stage.pos.first())
                .and_then(|v| expr_to_path3(state, v))
                .ok_or_else(|| "tube() requires path=[[x,y,z],...]".to_string())?;
            let r = stage.num(state, 1, "r|radius|r0", 0.04);
            let r1 = stage.opt_num(state, 2, "r1|radius_end|end_r");
            let segs = stage.u32_arg(state, 3, "segs|segments", 24);
            let subdiv = stage.u32_arg(state, 4, "subdiv|smooth", 4);
            let closed = stage.bool_arg(state, 99, "closed", false);
            let cap = stage.bool_arg(state, 99, "cap|cap_ends", true);
            create_asset(
                shared,
                make_name(state, "Tube"),
                CinemaAssetSpec::SweptTube {
                    path,
                    radius: r,
                    radius_end: r1,
                    segments: segs,
                    subdiv,
                    closed,
                    cap_ends: cap,
                },
            )
        }
        "extrude2d" | "prism" => {
            let points = stage
                .kw_val("points|pts|poly|profile")
                .or_else(|| stage.pos.first())
                .and_then(|v| expr_to_profile2(state, v))
                .ok_or_else(|| "extrude2d() requires points=[[x,z],...]".to_string())?;
            let h = stage.num(state, 1, "h|height|depth", 0.2);
            let bevel = stage.num(state, 2, "bevel|chamfer|r", 0.0);
            create_asset(
                shared,
                make_name(state, "Extrude2D"),
                CinemaAssetSpec::Extrude2D {
                    points,
                    height: h,
                    bevel,
                },
            )
        }
        "gear" => {
            let teeth = stage.u32_arg(state, 0, "teeth|t", 32);
            let r = stage.num(state, 1, "r|pitch_radius|radius", 0.5);
            let thick = stage.num(state, 2, "thick|thickness|h", 0.08);
            let spokes = stage.u32_arg(state, 3, "spokes|s", 5);
            let bore = stage.num(state, 4, "bore|bore_radius", r * 0.16);
            let bevel = stage.num(state, 5, "bevel", 0.008);
            create_asset(
                shared,
                make_name(state, "Gear"),
                CinemaAssetSpec::InvoluteGear {
                    teeth,
                    pitch_radius: r,
                    thickness: thick,
                    bore_radius: bore,
                    spokes,
                    rim_width: 0.08,
                    spoke_width: 0.05,
                    bevel,
                },
            )
        }
        "spring" => {
            let turns = stage.num(state, 0, "turns", 4.5);
            let r0 = stage.num(state, 1, "r0|inner|inner_radius", 0.10);
            let r1 = stage.num(state, 2, "r1|outer|outer_radius", 0.42);
            let h = stage.num(state, 3, "h|height", 0.0);
            let wire = stage.num(state, 4, "wire|wire_radius", 0.012);
            create_asset(
                shared,
                make_name(state, "Spring"),
                CinemaAssetSpec::HelicalSpring {
                    turns,
                    inner_radius: r0,
                    outer_radius: r1,
                    height: h,
                    wire_radius: wire,
                    steps_per_turn: 32,
                    wire_sides: 8,
                },
            )
        }
        "blade" | "hand" => {
            let len = stage.num(state, 0, "len|length", 0.65);
            let tail = stage.num(state, 1, "tail|tail_length", len * 0.22);
            let bw = stage.num(state, 2, "bw|base_width|w", 0.07);
            let tw = stage.num(state, 3, "tw|tip_width", 0.006);
            let ridge = stage.num(state, 4, "ridge|ridge_height", 0.02);
            create_asset(
                shared,
                make_name(state, "Blade"),
                CinemaAssetSpec::FacetedBlade {
                    length: len,
                    tail_length: tail,
                    base_width: bw,
                    tip_width: tw,
                    ridge_height: ridge,
                },
            )
        }
        "fluted_wall" | "backdrop" => {
            let w = stage.num(state, 0, "w|width", 4.8);
            let h = stage.num(state, 1, "h|height", 3.2);
            let d = stage.num(state, 2, "d|depth", 0.24);
            let flutes = stage.u32_arg(state, 3, "flutes", 24);
            create_asset(
                shared,
                make_name(state, "FlutedWall"),
                CinemaAssetSpec::FlutedBackdrop {
                    width: w,
                    height: h,
                    depth: d,
                    flutes,
                },
            )
        }
        "vase" => {
            let h = stage.num(state, 0, "h|height", 0.72);
            let r = stage.num(state, 1, "r|radius", 0.22);
            create_asset(
                shared,
                make_name(state, "Vase"),
                CinemaAssetSpec::SculptedVase {
                    height: h,
                    radius: r,
                    segments: 56,
                },
            )
        }
        "bowl" => {
            let r = stage.num(state, 0, "r|radius", 0.34);
            let h = stage.num(state, 1, "h|height", 0.16);
            create_asset(
                shared,
                make_name(state, "Bowl"),
                CinemaAssetSpec::JadeBowl {
                    radius: r,
                    height: h,
                    segments: 56,
                },
            )
        }
        "cyclorama" => {
            let w = stage.num(state, 0, "w|width", 14.0);
            let d = stage.num(state, 1, "d|depth", 10.0);
            let h = stage.num(state, 2, "h|height", 7.0);
            create_asset(
                shared,
                make_name(state, "Cyclorama"),
                CinemaAssetSpec::StudioCyclorama {
                    width: w,
                    depth: d,
                    height: h,
                    curve_radius: 2.2,
                },
            )
        }
        "import" => {
            let path = stage
                .str_arg(state, 0, "path|file")
                .ok_or_else(|| "import() requires a file path".to_string())?;
            let anim_time = stage.kn(state, "time|anim_time");
            let mut imported = Vec::new();
            commit_dsl_mut(
                shared,
                format!("Import {path}"),
                CommandSource::Script,
                &mut |scene| {
                    imported = bary_io::import_asset_at_time(scene, Path::new(&path), anim_time).map_err(|e| {
                        bary_command::CommandError::Scene(
                            bary_scene::SceneError::InvalidArgument(e.to_string()),
                        )
                    })?;
                    Ok(())
                },
            )?;
            let first = imported.first().copied();
            state.created_group = imported;
            Ok(first)
        }
        "env" | "sky" | "studio" => {
            let preset = stage
                .str_arg(state, 0, "preset|sky|sky_model")
                .unwrap_or_else(|| "luxury_studio".to_string());
            let (sky_model, mut sun_elevation_deg, mut sun_azimuth_deg, mut ambient_intensity, mut fog_density, mut tone_mapper) =
                match preset.as_str() {
                    "luxury_studio" | "studio_softbox_dome" => (Some(SkyModel::StudioSoftboxDome), None, None, Some(0.35), None, Some(ToneMapper::AgxPunchy)),
                    "golden_hour" | "sunset" => (Some(SkyModel::NishitaPhysical), Some(14.0), Some(140.0), Some(0.90), Some(0.003), Some(ToneMapper::AgxPunchy)),
                    "daylight" | "nishita" | "nishita_physical" => (Some(SkyModel::NishitaPhysical), Some(34.0), Some(145.0), Some(0.90), None, Some(ToneMapper::AgxPunchy)),
                    "neon_noir" | "night" | "night_city_glow" => (Some(SkyModel::NightCityGlow), None, None, Some(0.22), Some(0.018), Some(ToneMapper::AgxPunchy)),
                    "black_studio" | "dark" => (Some(SkyModel::BlackStudio), None, None, Some(0.08), None, Some(ToneMapper::AgxPunchy)),
                    "studio_gradient" => (Some(SkyModel::StudioGradient), None, None, None, None, Some(ToneMapper::AgxPunchy)),
                    _ => (Some(SkyModel::StudioSoftboxDome), None, None, None, None, Some(ToneMapper::AgxPunchy)),
                };
            if let Some(tm) = stage.str_arg(state, 99, "tm|tonemap|tone_mapper") {
                tone_mapper = Some(match tm.as_str() {
                    "agx" | "agx_base" => ToneMapper::AgxBase,
                    "aces" | "aces_filmic" => ToneMapper::AcesFilmic,
                    "neutral" => ToneMapper::Neutral,
                    _ => ToneMapper::AgxPunchy,
                });
            }
            if let Some(v) = stage.kn(state, "elev|elevation|sun_elevation_deg") {
                sun_elevation_deg = Some(v);
            }
            if let Some(v) = stage.kn(state, "azim|azimuth|sun_azimuth_deg") {
                sun_azimuth_deg = Some(v);
            }
            if let Some(v) = stage.kn(state, "fog|fog_density") {
                fog_density = Some(v);
            }
            if let Some(v) = stage.kn(state, "ambient|ambient_intensity") {
                ambient_intensity = Some(v);
            }
            exec_cmd(
                shared,
                Command::SetCinemaEnvironment {
                    sky_model,
                    sun_elevation_deg,
                    sun_azimuth_deg,
                    turbidity: stage.kn(state, "turbidity"),
                    ozone: stage.kn(state, "ozone"),
                    hdri_path: stage.str_arg(state, 99, "hdri|hdri_path"),
                    fog_density,
                    fog_height_falloff: stage.kn(state, "fog_falloff|fog_height_falloff"),
                    fog_anisotropy: stage.kn(state, "fog_g|fog_anisotropy"),
                    fog_albedo: stage.kv3(state, "fog_color|fog_albedo"),
                    tone_mapper,
                    exposure: stage.kn(state, "exp|exposure"),
                    ambient_intensity,
                    bloom_intensity: stage.kn(state, "bloom|bloom_intensity"),
                    bloom_threshold: stage.kn(state, "bloom_thresh|bloom_threshold"),
                    vignette: stage.kn(state, "vignette"),
                    chromatic_aberration: stage.kn(state, "ca|chromatic_aberration"),
                    film_grain: stage.kn(state, "grain|film_grain"),
                    bokeh_blades: stage
                        .kn(state, "bokeh|bokeh_blades")
                        .map(|v| v.round().clamp(0.0, 12.0) as u32),
                    shutter_angle: stage.kn(state, "shutter|shutter_angle"),
                },
            )?;
            let bg_rot = stage
                .opt_num(state, 99, "hdri_rot|bg_rot|env_rot|background_rotation")
                .or_else(|| {
                    stage
                        .opt_num(state, 99, "hdri_rot_deg|bg_rot_deg")
                        .map(f32::to_radians)
                });
            if let Some(rot) = bg_rot
                && rot.is_finite()
                && let Ok(mut eng) = shared.engine.lock()
            {
                eng.scene_mut().environment.background_rotation = rot;
                eng.scene_mut().bump_version();
            }
            Ok(None)
        }
        "light" | "softbox" => {
            let name = stage.str_arg(state, 0, "name").unwrap_or_else(|| state.auto_name("Light"));
            let pos = stage.vec3_arg(state, 1, "pos|position", [-2.5, 3.2, 2.5]);
            let target = stage.vec3_arg(state, 2, "target|at", [0.0, 0.5, 0.0]);
            let size = stage.vec2_arg(state, 3, "size", [2.4, 2.0]);
            let color = stage.vec3_arg(state, 99, "color|col", [1.0, 0.98, 0.95]);
            let (mut intensity, mut unit) = (
                stage.num(state, 99, "intensity|power|i", 12.0),
                stage.str_arg(state, 99, "unit").as_deref().and_then(bary_scene::LightUnit::from_str_opt).unwrap_or(bary_scene::LightUnit::Legacy),
            );
            for (k, u) in [("watts", bary_scene::LightUnit::Watts), ("candela", bary_scene::LightUnit::Candela), ("lux", bary_scene::LightUnit::Lux)] {
                if let Some(v) = stage.kn(state, k) {
                    intensity = v;
                    unit = u;
                    break;
                }
            }
            let res = exec_cmd(
                shared,
                Command::CreateAreaLight {
                    name,
                    is_disk: stage.bool_arg(state, 99, "disk|is_disk", false),
                    position: pos,
                    target,
                    size,
                    color,
                    intensity,
                    spread_deg: stage.num(state, 99, "spread|spread_deg", 120.0),
                    visible_to_camera: stage.bool_arg(state, 99, "visible|visible_to_camera", false),
                },
            )?;
            let kind_str = stage.str_arg(state, 99, "kind");
            let cone_outer = stage.kn(state, "cone|outer_cone");
            let cone_inner = stage.kn(state, "inner_cone");
            let dir_opt = stage.kw_val("dir").map(|_| stage.vec3_arg(state, 99, "dir", [0.0, -1.0, 0.0]));
            if let Some(lid) = res.light_id
                && (unit != bary_scene::LightUnit::Legacy || kind_str.is_some() || cone_outer.is_some() || dir_opt.is_some())
                && let Ok(mut eng) = shared.engine.lock()
                && let Some(l) = eng.scene_mut().lights.get_mut(&lid)
            {
                l.unit = unit;
                if let Some(d) = dir_opt {
                    l.direction = bary_math::Vec3::from_array(d).normalize_or(bary_math::Vec3::NEG_Y);
                }
                if let Some(k) = kind_str.as_deref() {
                    l.kind = match k.as_bytes().first().map(|b| b.to_ascii_lowercase()) {
                        Some(b'p') => bary_scene::LightKind::Point,
                        Some(b's') if k.eq_ignore_ascii_case("sun") => bary_scene::LightKind::Directional,
                        Some(b's') => bary_scene::LightKind::Spot,
                        Some(b'd') if k.len() > 4 => bary_scene::LightKind::Directional,
                        Some(b'd') => bary_scene::LightKind::DiskArea,
                        _ => l.kind,
                    };
                }
                if let Some(oc) = cone_outer {
                    l.outer_cone_deg = oc.clamp(1.0, 89.5);
                    l.inner_cone_deg = cone_inner.unwrap_or(l.outer_cone_deg * 0.75).clamp(0.5, l.outer_cone_deg);
                }
                eng.scene_mut().bump_version();
            }
            Ok(None)
        }
        "frame" => {
            let padding = stage.num(state, 0, "padding|pad", 1.35);
            let view_direction = stage.kw_val("dir|view_direction").map(|_| {
                stage.vec3_arg(state, 99, "dir|view_direction", [-0.7, 0.55, 0.85])
            });
            exec_cmd(
                shared,
                Command::FrameTargets {
                    camera_id: None,
                    entity_ids: Vec::new(),
                    view_direction,
                    padding,
                },
            )?;
            Ok(None)
        }
        "cam" | "camera" => {
            let ortho_opt = stage.kn(state, "ortho|ortho_half_height");
            let focus_opt = stage.kn(state, "focus|focus_distance");
            let aperture_opt = stage.kn(state, "aperture|dof");
            let fstop_opt = stage.kn(state, "fstop|f_stop");
            if let Some(mode) = stage.str_arg(state, 0, "mode")
                && mode.eq_ignore_ascii_case("auto")
            {
                let padding = stage.num(state, 1, "padding|pad", 1.35);
                let view_direction = stage.kw_val("dir|view_direction").map(|_| {
                    stage.vec3_arg(state, 99, "dir|view_direction", [-0.7, 0.55, 0.85])
                });
                exec_cmd(
                    shared,
                    Command::FrameTargets {
                        camera_id: None,
                        entity_ids: Vec::new(),
                        view_direction,
                        padding,
                    },
                )?;
                let fov_opt = stage.kn(state, "fov|fov_y_deg");
                let near_opt = stage.kn(state, "near|clip_start");
                let far_opt = stage.kn(state, "far|clip_end");
                let sx_opt = stage.kn(state, "shift_x");
                let sy_opt = stage.kn(state, "shift_y");
                if fov_opt.is_some()
                    || near_opt.is_some()
                    || far_opt.is_some()
                    || sx_opt.is_some()
                    || sy_opt.is_some()
                {
                    exec_cmd(
                        shared,
                        Command::UpdateCamera {
                            camera_id: None,
                            position: None,
                            target: None,
                            fov_y_deg: fov_opt,
                            near: near_opt,
                            far: far_opt,
                            shift_x: sx_opt,
                            shift_y: sy_opt,
                            set_active: false,
                        },
                    )?;
                }
            } else {
                let pos = stage.vec3_arg(state, 0, "pos|position", [-2.6, 2.0, 3.4]);
                let target = stage.vec3_arg(state, 1, "target|at", [0.0, 0.5, 0.0]);
                let fov = stage.num(state, 2, "fov|fov_y_deg", 38.0);
                let near = stage.kn(state, "near|clip_start");
                let far = stage.kn(state, "far|clip_end");
                let shift_x = stage.kn(state, "shift_x");
                let shift_y = stage.kn(state, "shift_y");
                exec_cmd(
                    shared,
                    Command::UpdateCamera {
                        camera_id: None,
                        position: Some(pos),
                        target: Some(target),
                        fov_y_deg: Some(fov),
                        near,
                        far,
                        shift_x,
                        shift_y,
                        set_active: false,
                    },
                )?;
            }
            if (ortho_opt.is_some()
                || focus_opt.is_some()
                || aperture_opt.is_some()
                || fstop_opt.is_some())
                && let Ok(mut eng) = shared.engine.lock()
            {
                let cam = eng.scene_mut().active_camera_mut();
                if let Some(hh) = ortho_opt {
                    cam.ortho_half_height = if hh.is_finite() && hh > 1e-4 { hh } else { 0.0 };
                }
                if let Some(fd) = focus_opt {
                    cam.dof_focus_distance = fd.max(0.0);
                }
                if let Some(ap) = aperture_opt {
                    cam.dof_aperture = ap.clamp(0.0, 2.0);
                } else if let Some(fs) = fstop_opt {
                    let focal_mm = 12.0 / (cam.fov_y_deg.clamp(5.0, 140.0).to_radians() * 0.5).tan().max(1e-4);
                    cam.dof_aperture = bary_scene::Camera::f_stop_to_aperture_radius(fs, focal_mm);
                }
                eng.scene_mut().bump_version();
            }
            Ok(None)
        }
        "audit" => {
            let autofix = stage.bool_arg(state, 0, "autofix|fix", true);
            let res = if autofix {
                run_scene_autofix(shared, AutofixOptions::default())?
            } else {
                run_scene_audit(shared, false)?
            };
            state.audit_report = Some(res);
            Ok(None)
        }
        "eval" => {
            let autofix = stage.bool_arg(state, 0, "autofix|fix", false);
            let res = crate::eval::eval_scene_json(shared, autofix)?;
            state.eval_report = Some(res);
            Ok(None)
        }
        "orbit" => {
            let frames = stage.u32_arg(state, 0, "frames|n", 60).max(2);
            let fps = stage.num(state, 1, "fps", 30.0).max(1.0);
            let angle_deg = stage.num(state, 2, "angle|deg", 90.0);
            let dur = (frames - 1) as f32 / fps;
            exec_cmd(
                shared,
                Command::AnimConfigure {
                    fps: Some(fps),
                    duration: Some(dur),
                    looping: Some(false),
                },
            )?;
            let (cam_id, start_pos, target) = {
                let eng = lock_eng(shared)?;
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
                exec_cmd(
                    shared,
                    Command::AnimAddKeyframe {
                        target: TrackTarget::CameraPosition {
                            camera_id: CameraId(cam_id),
                        },
                        time: dur * frac,
                        value: p,
                        interpolation: InterpolationMode::Linear,
                    },
                )?;
            }
            Ok(None)
        }
        "export" => {
            if state.opts.skip_exports {
                return Ok(None);
            }
            let path = stage
                .str_arg(state, 0, "path|file|out")
                .ok_or_else(|| "export() requires output file path".to_string())?;
            let lower = path.to_ascii_lowercase();
            let res = if lower.ends_with(".barys") {
                call_json(shared, "scene_save", dsl_obj(&[("path", Value::from(path.as_str()))]))?
            } else if lower.ends_with(".html") || lower.ends_with(".htm") {
                call_json(
                    shared,
                    "export_bary_web_html",
                    dsl_obj(&[("path", Value::from(path.as_str())), ("include_html", Value::Bool(false))]),
                )?
            } else if lower.ends_with(".bary.json") {
                call_json(shared, "export_bary_ir", dsl_obj(&[("path", Value::from(path.as_str()))]))?
            } else {
                call_json(shared, "io_export", dsl_obj(&[("path", Value::from(path.as_str()))]))?
            };
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            state.exports.push(dsl_obj(&[
                ("path", Value::String(path)),
                ("bytes", Value::from(bytes)),
                ("meta", res),
            ]));
            Ok(None)
        }
        "render" => {
            if state.opts.skip_renders {
                return Ok(None);
            }
            let path = stage
                .str_arg(state, 0, "path|file|out")
                .ok_or_else(|| "render() requires output PNG path".to_string())?;
            let w = stage.u32_arg(state, 1, "w|width", 1280);
            let h = stage.u32_arg(state, 2, "h|height", 720);
            let spp = stage.u32_arg(state, 3, "spp|samples", 64);
            let bounces = stage.u32_arg(state, 4, "bounces|max_bounces", 8);
            let denoise = stage.bool_arg(state, 99, "denoise", true);
            let aperture = stage.num(state, 99, "aperture|dof", 0.0);
            let focus = stage.num(state, 99, "focus|focus_distance", 4.0);
            let mode = stage
                .str_arg(state, 99, "mode")
                .unwrap_or_else(|| "pathtrace".to_string());
            let res = if mode == "pbr" || mode == "quad" || mode == "cpu" {
                call_json(
                    shared,
                    "viewport_render",
                    dsl_obj(&[
                        ("width", Value::from(w)),
                        ("height", Value::from(h)),
                        ("shading", Value::from("pbr")),
                        ("quad_view", Value::Bool(mode == "quad")),
                        ("save_path", Value::from(path.as_str())),
                        ("include_image", Value::Bool(false)),
                    ]),
                )?
            } else {
                call_json(
                    shared,
                    "pathtrace_render",
                    dsl_obj(&[
                        ("width", Value::from(w)),
                        ("height", Value::from(h)),
                        ("samples", Value::from(spp)),
                        ("max_bounces", Value::from(bounces)),
                        ("denoise", Value::Bool(denoise)),
                        ("aperture", Value::from(aperture)),
                        ("focus_distance", Value::from(focus)),
                        ("save_path", Value::from(path.as_str())),
                        ("include_image", Value::Bool(false)),
                    ]),
                )?
            };
            state.renders.push(dsl_obj(&[
                ("path", Value::String(path)),
                ("mode", Value::String(mode)),
                ("result", res),
            ]));
            Ok(None)
        }
        #[cfg(feature = "full-tools")]
        "render_video" => {
            if state.opts.skip_renders {
                return Ok(None);
            }
            let dir = stage
                .str_arg(state, 0, "dir|output_dir|out")
                .ok_or_else(|| "render_video() requires output directory".to_string())?;
            let frames = stage.u32_arg(state, 1, "frames|n", 60);
            let w = stage.u32_arg(state, 2, "w|width", 1280);
            let h = stage.u32_arg(state, 3, "h|height", 720);
            let spp = stage.u32_arg(state, 4, "spp|samples", 24);
            let bounces = stage.u32_arg(state, 5, "bounces|max_bounces", 6);
            let res = call_json(
                shared,
                "cinema_render_sequence",
                dsl_obj(&[
                    ("output_dir", Value::from(dir.as_str())),
                    ("frames", Value::from(frames)),
                    ("width", Value::from(w)),
                    ("height", Value::from(h)),
                    ("samples", Value::from(spp)),
                    ("max_bounces", Value::from(bounces)),
                    ("temporal_reuse", Value::Bool(true)),
                ]),
            )?;
            state.renders.push(dsl_obj(&[
                ("output_dir", Value::String(dir)),
                ("mode", Value::from("video_sequence")),
                ("result", res),
            ]));
            Ok(None)
        }
        #[cfg(not(feature = "full-tools"))]
        "render_video" => Err("render_video() requires bary or bary-pro".to_string()),
        other => Err(format!("unknown Bary-Pipe command '{other}'")),
    }
}

#[inline(never)]
fn commit_dsl_mut(
    shared: &SharedEngine,
    label: String,
    source: CommandSource,
    f: &mut dyn FnMut(&mut bary_scene::Scene) -> Result<(), bary_command::CommandError>,
) -> Result<(), String> {
    {
        let mut eng = lock_eng(shared)?;
        eng.commit_external_mutation(label, source, |scene| f(scene))
            .map_err(|e| e.to_string())?;
    }
    shared.notify_changed();
    Ok(())
}

/// Hollow out a solid entity mesh by exact wall thickness `thickness`, optionally opening one face
/// (`"top" | "bottom" | "front" | "back" | "left" | "right" | "none"`), via `f64` CSG difference.
fn apply_shell_op(
    shared: &SharedEngine,
    current: EntityId,
    thickness: f32,
    open_face: &str,
) -> Result<(), String> {
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err("shell() requires thickness > 0".to_string());
    }
    commit_dsl_mut(
        shared,
        format!("Shell Entity #{current} (t={thickness})"),
        CommandSource::Mcp,
        &mut |scene| {
            let world_mat = scene.world_matrix(current);
            let inv_world = world_mat.inverse();
            let mid = scene
                .entities
                .get(&current)
                .and_then(|e| e.mesh_id)
                .ok_or(bary_command::CommandError::Scene(
                    bary_scene::SceneError::EntityNotFound(current),
                ))?;
            let local_mesh = scene
                .meshes
                .get(&mid)
                .ok_or(bary_command::CommandError::Scene(
                    bary_scene::SceneError::EntityNotFound(current),
                ))?
                .mesh
                .clone();

            let outer_world = local_mesh.transformed(world_mat);
            let b = outer_world.compute_aabb();
            if !b.is_valid() {
                return Err(bary_command::CommandError::Scene(
                    bary_scene::SceneError::InvalidArgument(
                        "shell() target mesh has invalid bounds".into(),
                    ),
                ));
            }
            let size = b.size();
            let min_dim = size.x.min(size.y).min(size.z);
            if thickness * 2.0 >= min_dim {
                return Err(bary_command::CommandError::Scene(
                    bary_scene::SceneError::InvalidArgument(format!(
                        "shell() thickness {thickness} must be < half min dimension ({:.4})",
                        min_dim * 0.5
                    )),
                ));
            }

            let mut cmin = b.min + Vec3::splat(thickness);
            let mut cmax = b.max - Vec3::splat(thickness);
            let protrude = thickness.max(0.02);
            match open_face.to_ascii_lowercase().as_str() {
                "top" | "+y" | "up" => cmax.y = b.max.y + protrude,
                "bottom" | "-y" | "down" => cmin.y = b.min.y - protrude,
                "front" | "+z" => cmax.z = b.max.z + protrude,
                "back" | "-z" => cmin.z = b.min.z - protrude,
                "right" | "+x" => cmax.x = b.max.x + protrude,
                "left" | "-x" => cmin.x = b.min.x - protrude,
                "none" | "" | "closed" => {}
                other => {
                    return Err(bary_command::CommandError::Scene(
                        bary_scene::SceneError::InvalidArgument(format!(
                            "unknown shell open face '{other}'"
                        )),
                    ));
                }
            }

            let mut cavity = outer_world.clone();
            let csize = cmax - cmin;
            for v in &mut cavity.vertices {
                let p = v.pos();
                let u = Vec3::new(
                    (p.x - b.min.x) / size.x.max(1e-6),
                    (p.y - b.min.y) / size.y.max(1e-6),
                    (p.z - b.min.z) / size.z.max(1e-6),
                );
                let np = cmin + u * csize;
                v.position = np.to_array();
            }
            cavity.recompute_normals();

            let diff_world =
                bary_geo::csg_boolean(&outer_world, &cavity, bary_geo::BooleanOp::Difference);
            let mut result_local = diff_world.transformed(inv_world);
            result_local.clean_mesh(1e-4, 1e-10);

            if let Some(asset) = scene.meshes.get_mut(&mid) {
                asset.mesh = result_local;
                asset.mesh.bump_generation();
            }
            scene.bump_version();
            Ok(())
        },
    )
}

#[inline(never)]
fn parse_axis_arg(
    state: &ExecState,
    stage: &CallExpr,
    idx: usize,
    default_axis: u8,
) -> Result<u8, String> {
    if let Some(s) = stage.str_arg(state, idx, "axis") {
        match s.to_ascii_lowercase().as_str() {
            "x" => Ok(0),
            "y" => Ok(1),
            "z" => Ok(2),
            other => Err(format!(
                "{}() axis must be 'x', 'y', 'z' (or 0/1/2), got '{other}'",
                stage.name
            )),
        }
    } else {
        Ok(stage.u32_arg(state, idx, "axis", default_axis as u32).min(2) as u8)
    }
}

#[inline(never)]
fn mutate_mesh_cow(
    shared: &SharedEngine,
    current: EntityId,
    label: &str,
    suffix: &str,
    f: &mut dyn FnMut(&mut bary_geo::TriMesh),
) -> Result<(), String> {
    commit_dsl_mut(shared, label.to_string(), CommandSource::Script, &mut |scene| {
        let old_mid = scene
            .entities
            .get(&current)
            .and_then(|e| e.mesh_id)
            .ok_or(not_found_err(current))?;
        let shared_mesh = scene
            .entities
            .values()
            .filter(|e| e.mesh_id == Some(old_mid))
            .count()
            > 1;
        let target_mid = if shared_mesh {
            let (name, cloned) = {
                let a = scene.meshes.get(&old_mid).ok_or(not_found_err(current))?;
                (format!("{}_{suffix}", a.name), a.mesh.clone())
            };
            let new_mid = scene.add_mesh(name, cloned);
            if let Some(ent) = scene.entities.get_mut(&current) {
                ent.mesh_id = Some(new_mid);
            }
            new_mid
        } else {
            old_mid
        };
        if let Some(asset) = scene.meshes.get_mut(&target_mid) {
            f(&mut asset.mesh);
        }
        Ok(())
    })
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
                .str_arg(state, 0, "name")
                .ok_or_else(|| "name() requires a string".to_string())?;
            let mut eng = lock_eng(shared)?;
            if let Some(ent) = eng.scene_mut().entities.get_mut(&current) {
                ent.name = new_name.clone();
                eng.scene_mut().bump_version();
            }
            state.vars.insert(new_name, current);
            Ok(current)
        }
        "parent" => {
            let key = stage
                .str_arg(state, 0, "parent|to")
                .ok_or_else(|| "parent() requires an entity/variable".to_string())?;
            let pid = state.resolve_entity(shared, &key)?;
            exec_cmd(shared, Command::SetParent { entity_id: current, parent: Some(pid) })?;
            Ok(current)
        }
        "tag" | "tags" => {
            let mut tags = Vec::new();
            for expr in &stage.pos {
                if let Some(ScalarVal::Str(s)) = eval_scalar(state, expr).ok().flatten() {
                    tags.push(s);
                }
            }
            exec_cmd(shared, Command::SetTags { entity_id: current, tags })?;
            Ok(current)
        }
        "pos" | "at" => {
            let p = stage.vec3_arg(state, 0, "pos|p", [0.0, 0.0, 0.0]);
            xform_entity(shared, current, Some(p), None, None, false)
        }
        "move" | "translate" => {
            let d = stage.vec3_arg(state, 0, "delta|d", [0.0, 0.0, 0.0]);
            xform_entity(shared, current, Some(d), None, None, true)
        }
        "rot" | "rotate" => {
            let r = stage.vec3_arg(state, 0, "deg|rot", [0.0, 0.0, 0.0]);
            xform_entity(shared, current, None, Some(r), None, false)
        }
        "scale" => {
            let s = if stage.pos.len() == 1
                && let Some(u) = stage.opt_num(state, 0, "")
            {
                [u; 3]
            } else {
                stage.vec3_arg(state, 0, "s|scale", [1.0, 1.0, 1.0])
            };
            xform_entity(shared, current, None, None, Some(s), false)
        }
        "ground" => {
            let (min_y, cur) = {
                let eng = lock_eng(shared)?;
                let my = eng.scene().world_aabb(current).map(|b| b.min.y).unwrap_or(0.0);
                let c = eng.scene().entities.get(&current).map(|e| e.transform.translation.to_array()).unwrap_or([0.0; 3]);
                (my, c)
            };
            let gap = stage.num(state, 0, "gap|y", 0.0);
            xform_entity(shared, current, Some([cur[0], cur[1] - min_y + gap, cur[2]]), None, None, false)
        }
        "place" => {
            let spec = stage.str_arg(state, 0, "on|target|at").ok_or_else(|| {
                "place() requires on=\"$target.top\" (or .bottom/.center/.front/.back/.left/.right)"
                    .to_string()
            })?;
            let (target_key, anchor) = match spec.rsplit_once('.') {
                Some((t, a)) => (t, a.to_ascii_lowercase()),
                None => (spec.as_str(), "top".to_string()),
            };
            let target_id = state.resolve_entity(shared, target_key)?;
            let gap = stage.num(state, 99, "gap|offset", 0.0);
            let dx = stage.num(state, 99, "dx", 0.0);
            let dy = stage.num(state, 99, "dy", 0.0);
            let dz = stage.num(state, 99, "dz", 0.0);

            let (tb, sb, cur_pos) = {
                let eng = lock_eng(shared)?;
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
            xform_entity(shared, current, Some(next_pos), None, None, false)
        }
        "cut" | "sub" | "diff" | "union" | "add" | "intersect" => {
            let boolean_op = match stage.name.as_str() {
                "cut" | "sub" | "diff" => BooleanOp::Difference,
                "union" | "add" => BooleanOp::Union,
                _ => BooleanOp::Intersection,
            };
            let keep = stage.bool_arg(state, 1, "keep", false);
            let operand_expr = stage
                .pos
                .first()
                .or_else(|| stage.kw_val("cutter|with|target"))
                .cloned();
            let (cutter_ids, delete_cutter) = if let Some(ExprVal::Chain(inline_chain)) = operand_expr
            {
                let cids = run_inline_chain_group(shared, state, &inline_chain)?;
                (cids, true)
            } else {
                let key = stage
                    .str_arg(state, 0, "cutter|with|target")
                    .ok_or_else(|| {
                        format!(
                            "{}() requires an entity/variable or inline primitive/pipe",
                            stage.name
                        )
                    })?;
                (state.resolve_group(shared, &key)?, !keep)
            };
            for cid in cutter_ids {
                exec_cmd(
                    shared,
                    Command::MeshBoolean {
                        target_entity_id: current,
                        cutter_entity_id: cid,
                        boolean_op,
                        delete_cutter,
                    },
                )?;
            }
            Ok(current)
        }
        "bevel" | "chamfer" => {
            let width = stage.num(state, 0, "r|w|width|radius", 0.08);
            let segments = stage.u32_arg(state, 1, "segs|segments", 1);
            exec_cmd(shared, Command::MeshBevel { entity_id: current, width, segments })?;
            Ok(current)
        }
        "extrude" => {
            let normal = face_selector_to_normal(state, stage, 0).unwrap_or([0.0, 1.0, 0.0]);
            let distance = stage
                .opt_num(state, 1, "dist|distance|d|h")
                .or_else(|| stage.opt_num(state, 0, ""))
                .unwrap_or(0.4);
            let min_dot = stage.num(state, 99, "min_dot", 0.85);
            exec_cmd(
                shared,
                Command::MeshExtrude {
                    entity_id: current,
                    face_indices: Vec::new(),
                    normal_filter: Some(normal),
                    min_dot,
                    distance,
                    direction: None,
                },
            )?;
            Ok(current)
        }
        "inset" => {
            let normal = face_selector_to_normal(state, stage, 0).unwrap_or([0.0, 1.0, 0.0]);
            let thickness = stage
                .opt_num(state, 1, "t|thickness|amount")
                .or_else(|| stage.opt_num(state, 0, ""))
                .unwrap_or(0.15);
            let depth = stage.num(state, 2, "depth|d", 0.0);
            let min_dot = stage.num(state, 99, "min_dot", 0.85);
            exec_cmd(
                shared,
                Command::MeshInset {
                    entity_id: current,
                    face_indices: Vec::new(),
                    normal_filter: Some(normal),
                    min_dot,
                    thickness,
                    depth,
                },
            )?;
            Ok(current)
        }
        "shell" => {
            let thickness = stage.num(state, 0, "t|thickness|wall", 0.08);
            let open = stage
                .str_arg(state, 1, "open|face")
                .unwrap_or_else(|| "top".to_string());
            apply_shell_op(shared, current, thickness, &open)?;
            Ok(current)
        }
        "subdiv" | "smooth_subdiv" => {
            let iterations = stage.u32_arg(state, 0, "iterations|levels|n", 1);
            exec_cmd(shared, Command::MeshSubdivide { entity_id: current, iterations })?;
            Ok(current)
        }
        "smooth" => {
            let iterations = stage.u32_arg(state, 0, "iterations|n", 3);
            let factor = stage.num(state, 1, "factor|f", 0.4);
            exec_cmd(shared, Command::MeshSmooth { entity_id: current, iterations, factor })?;
            Ok(current)
        }
        "mirror" => {
            let axis = parse_axis_arg(state, stage, 0, 0)?;
            let keep_original = stage.bool_arg(state, 1, "keep|keep_original", true);
            exec_cmd(shared, Command::MeshMirror { entity_id: current, axis, keep_original })?;
            Ok(current)
        }
        "twist" => {
            let angle_deg = stage.num(state, 0, "deg|angle|angle_deg", 90.0);
            let axis = parse_axis_arg(state, stage, 1, 1)?;
            mutate_mesh_cow(shared, current, "Twist Mesh", "TW", &mut |mesh| {
                bary_geo::deform_twist_mesh(mesh, axis, angle_deg);
            })?;
            Ok(current)
        }
        "taper" => {
            let factor = stage.num(state, 0, "factor|f|amount", -0.5);
            let axis = parse_axis_arg(state, stage, 1, 1)?;
            mutate_mesh_cow(shared, current, "Taper Mesh", "TP", &mut |mesh| {
                bary_geo::deform_taper_mesh(mesh, axis, factor);
            })?;
            Ok(current)
        }
        "weld" | "clean" => {
            let eps = stage.num(state, 0, "eps|tolerance", 1e-4);
            commit_dsl_mut(shared, "Clean Mesh".to_string(), CommandSource::Script, &mut |scene| {
                let mid = scene.entities.get(&current).and_then(|e| e.mesh_id).ok_or(
                    not_found_err(current),
                )?;
                if let Some(asset) = scene.meshes.get_mut(&mid) {
                    asset.mesh.clean_mesh(eps, 1e-10);
                }
                Ok(())
            })?;
            Ok(current)
        }
        "mat" | "material" => {
            let preset = stage.str_arg(state, 0, "preset|name");
            let has_overrides = !stage.kw.is_empty()
                && !(stage.kw.len() == 1 && stage.kw_val("preset|name").is_some());

            let mat_id = if !has_overrides
                && let Some(ref p) = preset
                && let Some(&cached) = state.mat_cache.get(p)
            {
                cached
            } else {
                let mname = preset
                    .clone()
                    .unwrap_or_else(|| state.auto_name("Material"));
                let (mut p_opt, mut bc, mut met, mut rgh, mut m_ior, mut m_tr, mut m_cc, mut m_disp) =
                    (None, None, None, None, None, None, None, None);
                if let Some(ref p) = preset {
                    match p.as_str() {
                        "rose_gold" => { bc = Some([0.96, 0.67, 0.48, 1.0]); met = Some(1.0); rgh = Some(0.12); }
                        "blued_steel" => { bc = Some([0.08, 0.24, 0.86, 1.0]); met = Some(0.98); rgh = Some(0.09); m_cc = Some(0.6); }
                        "sapphire" => { p_opt = Some("crystal_glass".to_string()); m_ior = Some(1.42); m_disp = Some(0.022); }
                        "ruby" => { bc = Some([0.94, 0.08, 0.18, 1.0]); rgh = Some(0.03); m_ior = Some(1.77); m_tr = Some(0.92); m_disp = Some(0.03); }
                        "chrome" => { bc = Some([0.95, 0.96, 0.98, 1.0]); met = Some(1.0); rgh = Some(0.04); }
                        other => {
                            if let Some(hex_rgb) = parse_hex_rgb(other) {
                                bc = Some([hex_rgb[0], hex_rgb[1], hex_rgb[2], 1.0]);
                            } else {
                                p_opt = Some(other.to_string());
                            }
                        }
                    }
                }
                if let Some(c) = stage.kv3(state, "color|col") { bc = Some([c[0], c[1], c[2], 1.0]); }
                rgh = stage.kn(state, "rough|roughness").or(rgh);
                met = stage.kn(state, "metal|metallic").or(met);
                m_ior = stage.kn(state, "ior").or(m_ior);
                m_tr = stage.kn(state, "trans|transmission").or(m_tr);
                m_disp = stage.kn(state, "disp|dispersion").or(m_disp);
                m_cc = stage.kn(state, "clearcoat|cc").or(m_cc);
                let emit_col = stage.kv3(state, "emit|emissive");
                let emit_str = stage.kn(state, "emit_strength|emissive_strength");
                let (emissive, emissive_strength) = if emit_col.is_some() || emit_str.is_some() {
                    (Some(emit_col.unwrap_or([1.0, 0.85, 0.6])), Some(emit_str.unwrap_or(6.0)))
                } else {
                    (None, None)
                };
                let res = exec_cmd(
                    shared,
                    Command::CreateCinemaMaterial {
                        name: mname,
                        preset: p_opt,
                        base_color: bc,
                        metallic: met,
                        roughness: rgh,
                        emissive,
                        emissive_strength,
                        ior: m_ior,
                        transmission: m_tr,
                        clearcoat: m_cc,
                        clearcoat_roughness: stage.kn(state, "cc_rough|clearcoat_roughness"),
                        subsurface: stage.kn(state, "sss|subsurface"),
                        subsurface_color: stage.kv3(state, "sss_color|subsurface_color"),
                        subsurface_radius: stage.kv3(state, "sss_radius|subsurface_radius"),
                        anisotropy: stage.kn(state, "aniso|anisotropy"),
                        sheen: stage.kn(state, "sheen"),
                        sheen_tint: stage.kv3(state, "sheen_color|sheen_tint"),
                        absorption_color: stage.kv3(state, "abs_color|absorption_color"),
                        absorption_distance: stage.kn(state, "abs_dist|absorption_distance"),
                        dispersion: m_disp,
                        procedural_surface: None,
                    },
                )?;
                let mid = res.material_id.ok_or_else(|| "failed to create material".to_string())?.0;
                if has_overrides
                    && let Ok(mut eng) = shared.engine.lock()
                    && let Some(m) = eng.scene_mut().materials.get_mut(&MaterialId(mid))
                {
                    if stage.bool_arg(state, 99, "unlit", false) { m.unlit = true; }
                    let am = stage.str_arg(state, 99, "alpha_mode").map(|s| match s.as_str() {
                        "mask" => AlphaMode::Mask,
                        "blend" => AlphaMode::Blend,
                        _ => AlphaMode::Opaque,
                    });
                    if let Some(a) = stage.kn(state, "alpha|opacity") {
                        m.base_color[3] = a.clamp(0.0, 1.0);
                        if am.is_none() && a < 0.999 { m.alpha_mode = AlphaMode::Blend; }
                    }
                    if let Some(mode) = am { m.alpha_mode = mode; }
                    if stage.kw_val("double_sided").is_some() {
                        m.double_sided = stage.bool_arg(state, 99, "double_sided", true);
                    }
                    for (keys, dst, lo, hi) in [
                        ("alpha_cutoff|cutoff", &mut m.alpha_cutoff, 0.0, 1.0),
                        ("aniso_rot|anisotropy_rotation", &mut m.anisotropy_rotation, -6.3, 6.3),
                        ("sheen_rough|sheen_roughness", &mut m.sheen_roughness, 0.0, 1.0),
                        ("irid|iridescence", &mut m.iridescence, 0.0, 1.0),
                        ("irid_ior|iridescence_ior", &mut m.iridescence_ior, 1.0, 3.0),
                        ("irid_nm|iridescence_thickness_nm", &mut m.iridescence_thickness_nm, 0.0, 2000.0),
                        ("norm_scale|normal_scale", &mut m.normal_scale, 0.0, 10.0),
                    ] {
                        if let Some(v) = stage.kn(state, keys) { *dst = v.clamp(lo, hi); }
                    }
                    eng.scene_mut().bump_version();
                }
                if !has_overrides
                    && let Some(p) = preset
                {
                    state.mat_cache.insert(p, mid);
                }
                mid
            };

            exec_cmd(shared, Command::AssignMaterial { entity_id: current, material_id: MaterialId(mat_id) })?;
            Ok(current)
        }
        "color" | "vertex_color" => {
            let alpha = stage.kn(state, "alpha|a").unwrap_or(1.0).clamp(0.0, 1.0);
            let axis = parse_axis_arg(state, stage, 99, 1)?;
            let bottom = stage.kv3(state, "bottom|from");
            let top = stage.kv3(state, "top|to");
            let (c0, c1) = if let (Some(b), Some(t)) = (bottom, top) {
                ([b[0], b[1], b[2], alpha], Some([t[0], t[1], t[2], alpha]))
            } else {
                let rgb = if let Some(s) = stage.str_arg(state, 0, "hex|color")
                    && let Some(rgb) = parse_hex_rgb(&s)
                {
                    rgb
                } else {
                    stage.vec3_arg(state, 0, "color|rgb", [1.0, 1.0, 1.0])
                };
                ([rgb[0], rgb[1], rgb[2], alpha], None)
            };
            mutate_mesh_cow(shared, current, "Vertex Color", "VC", &mut |mesh| {
                bary_geo::set_mesh_vertex_color(mesh, c0, c1, axis);
            })?;
            Ok(current)
        }
        other => Err(format!("unknown pipe modifier '| {other}(...)'")),
    }
}

/// Group-aware pipe modifier dispatcher: preserves multi-entity groups across `array`/`radial`
/// so chained `array | array` forms a true 2D/3D grid and `radial | mat(...)` shades every instance!
fn apply_pipe_group(
    shared: &SharedEngine,
    state: &mut ExecState,
    group: Vec<EntityId>,
    stage: &CallExpr,
) -> Result<Vec<EntityId>, String> {
    match stage.name.as_str() {
        "array" => {
            let count = stage.u32_arg(state, 0, "count|n", 4).clamp(1, 256);
            let step = stage.vec3_arg(state, 1, "step|delta", [1.0, 0.0, 0.0]);
            let mut out = group.clone();
            let mut eng = lock_eng(shared)?;
            for &eid in &group {
                let Some(e) = eng.scene().entities.get(&eid) else {
                    continue;
                };
                let (base_t, base_r, base_s, mesh_id, mat_id, base_name) = (
                    e.transform.translation,
                    e.transform.rotation,
                    e.transform.scale,
                    e.mesh_id,
                    e.material_id,
                    e.name.clone(),
                );
                for k in 1..count {
                    let nid = eng.scene_mut().alloc_entity_id();
                    let mut tr = bary_math::Transform::IDENTITY;
                    tr.translation = base_t
                        + Vec3::new(step[0] * k as f32, step[1] * k as f32, step[2] * k as f32);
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
                    out.push(nid);
                }
            }
            eng.scene_mut().bump_version();
            Ok(out)
        }
        "radial" => {
            let count = stage.u32_arg(state, 0, "count|n", 12).clamp(1, 256);
            let radius = stage.num(state, 1, "r|radius", 1.0);
            let rot_align = stage.bool_arg(state, 2, "rotate|align", true);
            let mut out = group.clone();
            let mut eng = lock_eng(shared)?;
            for &eid in &group {
                let Some(e) = eng.scene().entities.get(&eid) else {
                    continue;
                };
                let (base_t, base_r, base_s, mesh_id, mat_id, base_name) = (
                    e.transform.translation,
                    e.transform.rotation,
                    e.transform.scale,
                    e.mesh_id,
                    e.material_id,
                    e.name.clone(),
                );
                if let Some(e0) = eng.scene_mut().entities.get_mut(&eid) {
                    e0.transform.translation = Vec3::new(base_t.x + radius, base_t.y, base_t.z);
                }
                for k in 1..count {
                    let theta = (k as f32 / count as f32) * std::f32::consts::TAU;
                    let nid = eng.scene_mut().alloc_entity_id();
                    let mut tr = bary_math::Transform::IDENTITY;
                    tr.translation = Vec3::new(
                        base_t.x + radius * theta.cos(),
                        base_t.y,
                        base_t.z + radius * theta.sin(),
                    );
                    tr.rotation = if rot_align {
                        bary_math::Quat::from_rotation_y(-theta) * base_r
                    } else {
                        base_r
                    };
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
                    out.push(nid);
                }
            }
            eng.scene_mut().bump_version();
            Ok(out)
        }
        "export" | "render" | "audit" | "eval" | "orbit" | "render_video" | "frame" => {
            run_creator(shared, state, stage, None)?;
            Ok(group)
        }
        _ => {
            let mut out = Vec::with_capacity(group.len());
            for eid in group {
                out.push(apply_pipe_modifier(shared, state, eid, stage)?);
            }
            Ok(out)
        }
    }
}

/// Execute a `Bary-Pipe` declarative script against `shared` with default options.
pub fn execute_bary_pipe(shared: &SharedEngine, script: &str) -> Result<Value, String> {
    execute_bary_pipe_with_options(shared, script, PipeOptions::default())
}

/// Execute a `Bary-Pipe` declarative script against `shared` with configurable `PipeOptions`.
pub fn execute_bary_pipe_with_options(
    shared: &SharedEngine,
    script: &str,
    opts: PipeOptions,
) -> Result<Value, String> {
    let t0 = Instant::now();
    let toks = tokenize(script)?;
    let mut parser = Parser { toks, pos: 0 };
    let stmts = parser.parse_program()?;
    let mut state = ExecState::new(opts);
    let mut last_group: Vec<EntityId> = Vec::new();

    for stmt in &stmts {
        match stmt {
            Statement::BindExpr { name, expr } => {
                if let ExprVal::Var(src_var) = expr
                    && let Some(&eid) = state.vars.get(src_var)
                {
                    state.vars.insert(name.clone(), eid);
                    if let Some(g) = state.groups.get(src_var).cloned() {
                        state.groups.insert(name.clone(), g);
                    }
                    continue;
                }
                if let Some(val) = eval_scalar(&state, expr)? {
                    state.scalars.insert(name.clone(), val);
                } else {
                    return Err(format!("cannot evaluate assignment '${name}'"));
                }
            }
            Statement::Pipe { bind, chain } => {
                let Some(first) = chain.first() else {
                    continue;
                };
                let mut cur_group: Vec<EntityId> = if first.name == "__ref"
                    && let Some(ExprVal::Var(v)) = first.pos.first()
                {
                    state.resolve_group(shared, v)?
                } else {
                    state.created_group.clear();
                    let first_opt = run_creator(shared, &mut state, first, bind.as_deref())?;
                    let mut g = std::mem::take(&mut state.created_group);
                    if g.is_empty()
                        && let Some(id) = first_opt
                    {
                        g.push(id);
                    }
                    g
                };
                if cur_group.is_empty() && chain.len() > 1 {
                    cur_group = last_group.clone();
                }
                for mod_stage in chain.iter().skip(1) {
                    if cur_group.is_empty() {
                        return Err(format!(
                            "modifier '| {}()' requires an active entity from the left side of '|'",
                            mod_stage.name
                        ));
                    }
                    cur_group = apply_pipe_group(shared, &mut state, cur_group, mod_stage)?;
                }
                if let Some(&first_eid) = cur_group.first() {
                    last_group = cur_group.clone();
                    if let Some(b) = bind {
                        state.vars.insert(b.clone(), first_eid);
                        state.groups.insert(b.clone(), cur_group);
                    }
                }
            }
        }
    }

    let (entities, vertices, triangles) = {
        let eng = lock_eng(shared)?;
        let sc = eng.scene();
        (sc.entities.len(), sc.total_vertices(), sc.total_triangles())
    };
    shared.notify_changed();

    let mut bindings = Map::new();
    for (k, v) in state.vars {
        bindings.insert(k, Value::from(v.0));
    }
    let mut params = Map::new();
    for (k, v) in state.scalars {
        params.insert(k, v.to_json());
    }

    let mut out_map = Map::with_capacity(12);
    out_map.insert("ok".into(), Value::Bool(true));
    out_map.insert("statements_executed".into(), Value::from(stmts.len()));
    out_map.insert(
        "elapsed_ms".into(),
        Value::from((t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0),
    );
    out_map.insert("entities".into(), Value::from(entities));
    out_map.insert("vertices".into(), Value::from(vertices));
    out_map.insert("triangles".into(), Value::from(triangles));
    out_map.insert("bindings".into(), Value::Object(bindings));
    out_map.insert("audit".into(), state.audit_report.unwrap_or(Value::Null));
    out_map.insert("exports".into(), Value::Array(state.exports));
    out_map.insert("renders".into(), Value::Array(state.renders));
    if !params.is_empty() {
        out_map.insert("params".into(), Value::Object(params));
    }
    if let Some(ev) = state.eval_report {
        out_map.insert("eval".into(), ev);
    }
    Ok(Value::Object(out_map))
}
