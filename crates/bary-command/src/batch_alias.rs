//! Symbolic intra-batch `"as"` / `"$alias"` reference resolution for atomic JSON batches.
//!
//! Enables an AI agent or script to author an entire multi-step creation, material assignment,
//! parenting, and transform pipeline in a single atomic transaction without round-trip ID polling:
//!
//! ```json
//! [
//!   { "op": "create_material", "name": "Gold", "metallic": 1.0, "as": "gold" },
//!   { "op": "create_primitive", "name": "Base", "primitive": { "kind": "cube", "size": [1,1,1] }, "material_id": "$gold", "as": "base" },
//!   { "op": "create_primitive", "name": "Cap", "primitive": { "kind": "uv_sphere", "radius": 0.4, "segments": 16, "rings": 8 }, "parent": "$base", "material_id": "$gold.material_id" },
//!   { "op": "transform_entity", "entity_id": "$base", "translation": [2.0, 0.5, 0.0] }
//! ]
//! ```

use crate::{Command, CommandResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Structured outcome returned by [`crate::CommandEngine::execute_batch_json`] and
/// [`crate::CommandEngine::execute_batch_json_with_label`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchJsonOutcome {
    pub dry_run: bool,
    pub label: String,
    pub steps_executed: usize,
    pub results: Vec<CommandResult>,
    /// Map from each `"as"` alias name to its bound IDs (`{ "id", "entity_id", "material_id", ... }`).
    pub aliases: BTreeMap<String, Value>,
    pub scene_version: u64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct AliasBinding {
    pub entity_id: Option<u64>,
    pub material_id: Option<u64>,
    pub light_id: Option<u64>,
    pub camera_id: Option<u64>,
    pub mesh_id: Option<u64>,
}

impl AliasBinding {
    pub(crate) fn from_result(res: &CommandResult) -> Self {
        Self {
            entity_id: res.entity_id.map(|id| id.0),
            material_id: res.material_id.map(|id| id.0),
            light_id: res.light_id.map(|id| id.0),
            camera_id: res.camera_id.map(|id| id.0),
            mesh_id: res.mesh_id.map(|id| id.0),
        }
    }

    pub(crate) fn primary_id(&self) -> Option<u64> {
        self.entity_id
            .or(self.material_id)
            .or(self.light_id)
            .or(self.camera_id)
            .or(self.mesh_id)
    }

    pub(crate) fn resolve_field(&self, field: &str) -> Option<u64> {
        match field {
            "id" => self.primary_id(),
            "entity_id" => self.entity_id,
            "material_id" => self.material_id,
            "light_id" => self.light_id,
            "camera_id" => self.camera_id,
            "mesh_id" => self.mesh_id,
            _ => None,
        }
    }

    pub(crate) fn resolve_for_key(&self, parent_key: Option<&str>) -> Option<u64> {
        match parent_key {
            Some("mesh_id") => self.mesh_id.or_else(|| self.primary_id()),
            Some("material_id") => self.material_id.or_else(|| self.primary_id()),
            Some("light_id") => self.light_id.or_else(|| self.primary_id()),
            Some("camera_id") => self.camera_id.or_else(|| self.primary_id()),
            Some("entity_id" | "parent" | "target_id" | "target_entity_id" | "cutter_entity_id" | "entity_ids") => {
                self.entity_id.or_else(|| self.primary_id())
            }
            _ => self.primary_id(),
        }
    }

    pub(crate) fn available_fields(&self) -> Vec<&'static str> {
        let mut fields = Vec::new();
        if self.entity_id.is_some() {
            fields.push("entity_id");
        }
        if self.material_id.is_some() {
            fields.push("material_id");
        }
        if self.light_id.is_some() {
            fields.push("light_id");
        }
        if self.camera_id.is_some() {
            fields.push("camera_id");
        }
        if self.mesh_id.is_some() {
            fields.push("mesh_id");
        }
        fields
    }

    pub(crate) fn to_json_value(&self) -> Value {
        let mut obj = serde_json::Map::new();
        if let Some(id) = self.primary_id() {
            obj.insert("id".into(), Value::Number(id.into()));
        }
        if let Some(id) = self.entity_id {
            obj.insert("entity_id".into(), Value::Number(id.into()));
        }
        if let Some(id) = self.material_id {
            obj.insert("material_id".into(), Value::Number(id.into()));
        }
        if let Some(id) = self.light_id {
            obj.insert("light_id".into(), Value::Number(id.into()));
        }
        if let Some(id) = self.camera_id {
            obj.insert("camera_id".into(), Value::Number(id.into()));
        }
        if let Some(id) = self.mesh_id {
            obj.insert("mesh_id".into(), Value::Number(id.into()));
        }
        Value::Object(obj)
    }
}

pub(crate) fn is_valid_alias_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Prepare a single batch JSON item: extract optional `"as"` alias, resolve all `"$alias"`
/// and `"$alias.<field>"` references against prior bindings, and deserialize into [`Command`].
pub(crate) fn parse_and_resolve_batch_item(
    raw_item: &Value,
    bindings: &BTreeMap<String, AliasBinding>,
) -> Result<(Option<String>, Command), String> {
    let mut obj = raw_item
        .as_object()
        .cloned()
        .ok_or_else(|| "batch item must be a JSON object".to_string())?;

    let alias_name = match obj.remove("as") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if !is_valid_alias_name(&s) {
                return Err(format!(
                    "invalid alias name '{s}': must match [A-Za-z_][A-Za-z0-9_-]*"
                ));
            }
            Some(s)
        }
        Some(other) => {
            return Err(format!(
                "'as' alias must be a string, got {}",
                json_type_name(&other)
            ));
        }
    };

    for (key, val) in obj.iter_mut() {
        if key == "op" {
            continue;
        }
        resolve_value_recursive(val, bindings, Some(key.as_str()), key)?;
    }

    let raw = serde_json::to_vec(&Value::Object(obj))
        .map_err(|e| format!("invalid command JSON: {e}"))?;
    let cmd: Command = serde_json::from_slice(&raw)
        .map_err(|e| format!("invalid command JSON: {e}"))?;
    Ok((alias_name, cmd))
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn resolve_value_recursive(
    val: &mut Value,
    bindings: &BTreeMap<String, AliasBinding>,
    parent_key: Option<&str>,
    path: &str,
) -> Result<(), String> {
    match val {
        Value::String(s) => {
            if let Some(escaped) = s.strip_prefix("$$") {
                *s = format!("${escaped}");
                return Ok(());
            }
            let Some(expr) = s.strip_prefix('$') else {
                return Ok(());
            };
            // Only treat `$<alpha|_>...` as symbolic references so literal strings like `"$99"` stay untouched.
            let Some(first) = expr.chars().next() else {
                return Ok(());
            };
            if !(first.is_ascii_alphabetic() || first == '_') {
                return Ok(());
            }

            let (alias_name, field_opt) = match expr.split_once('.') {
                Some((name, field)) => (name, Some(field)),
                None => (expr, None),
            };
            if !is_valid_alias_name(alias_name) {
                return Err(format!(
                    "invalid symbolic reference '${expr}' at field '{path}'"
                ));
            }

            let binding = bindings.get(alias_name).ok_or_else(|| {
                let avail: Vec<&str> = bindings.keys().map(String::as_str).collect();
                if avail.is_empty() {
                    format!(
                        "unresolved alias '${alias_name}' at field '{path}' (no aliases bound yet)"
                    )
                } else {
                    format!(
                        "unresolved alias '${alias_name}' at field '{path}' (bound aliases: {})",
                        avail.join(", ")
                    )
                }
            })?;

            let resolved_id = if let Some(field) = field_opt {
                if !matches!(
                    field,
                    "id" | "entity_id" | "material_id" | "light_id" | "camera_id" | "mesh_id"
                ) {
                    return Err(format!(
                        "unknown alias field '.{field}' in '${expr}' at field '{path}' (expected one of: id, entity_id, material_id, light_id, camera_id, mesh_id)"
                    ));
                }
                binding.resolve_field(field).ok_or_else(|| {
                    format!(
                        "alias '${alias_name}' has no '{field}' at field '{path}' (available: {})",
                        binding.available_fields().join(", ")
                    )
                })?
            } else {
                binding.resolve_for_key(parent_key).ok_or_else(|| {
                    format!("alias '${alias_name}' has no bindable ID at field '{path}'")
                })?
            };

            *val = Value::Number(resolved_id.into());
            Ok(())
        }
        Value::Array(arr) => {
            for (i, item) in arr.iter_mut().enumerate() {
                let child_path = format!("{path}[{i}]");
                resolve_value_recursive(item, bindings, parent_key, &child_path)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                let child_path = format!("{path}.{k}");
                resolve_value_recursive(v, bindings, Some(k.as_str()), &child_path)?;
            }
            Ok(())
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
    }
}
