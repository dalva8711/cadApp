//! Migration chain. Each step takes the *untyped* JSON of major N and rewrites it
//! in place to major N+1. Working on `serde_json::Value` means we never keep old
//! Rust types around, and unknown fields ride along untouched.
//!
//! v1 -> v2 (hypothetical earlier draft, used to prove the mechanism):
//!   1. rename: `extrude.length` -> `extrude.distance`
//!   2. rename: `parameter.value` -> `parameter.expr`, numbers become expression strings
//!   3. split: a 2-vector parameter `{"name":"plate","value":[60,40]}` becomes two scalar
//!      parameters `plate_x` and `plate_y` (new IDs from `next_id`), and every expression
//!      reference `plate.x` / `plate.y` is rewritten to `plate_x` / `plate_y`.

use crate::model::SCHEMA_VERSION;
use serde_json::{Map, Value, json};

#[derive(Debug, thiserror::Error)]
#[error("migrating schema v{from} -> v{}: {reason}", from + 1)]
pub struct MigrateError {
    pub from: u32,
    pub reason: String,
}

type Step = fn(&mut Value) -> Result<(), String>;

/// `MIGRATIONS[i]` migrates from major `i + 1` to `i + 2`.
pub const MIGRATIONS: &[Step] = &[migrate_v1_to_v2];

/// Oldest major we can still read.
pub const OLDEST_SUPPORTED: u32 = 1;

/// Migrate `doc` from major `from` up to `SCHEMA_VERSION`. Sets `schema_version`
/// after each step so a failure reports the exact step.
pub fn migrate(doc: &mut Value, from: u32) -> Result<(), MigrateError> {
    debug_assert_eq!(MIGRATIONS.len() as u32, SCHEMA_VERSION - OLDEST_SUPPORTED);
    let mut v = from;
    while v < SCHEMA_VERSION {
        let step = MIGRATIONS
            .get((v - OLDEST_SUPPORTED) as usize)
            .ok_or_else(|| MigrateError {
                from: v,
                reason: "no migration registered".into(),
            })?;
        step(doc).map_err(|reason| MigrateError { from: v, reason })?;
        v += 1;
        set(doc, "schema_version", json!(v)).map_err(|reason| MigrateError {
            from: v - 1,
            reason,
        })?;
        // A minor version is relative to its major: a migrated document starts at minor 0.
        if let Some(o) = doc.as_object_mut() {
            o.remove("schema_minor");
        }
    }
    Ok(())
}

fn set(doc: &mut Value, key: &str, val: Value) -> Result<(), String> {
    doc.as_object_mut()
        .ok_or("document is not an object")?
        .insert(key.into(), val);
    Ok(())
}

fn obj_mut<'a>(v: &'a mut Value, what: &str) -> Result<&'a mut Map<String, Value>, String> {
    v.as_object_mut()
        .ok_or_else(|| format!("{what} is not an object"))
}

fn arr_mut<'a>(doc: &'a mut Value, key: &str) -> Result<Option<&'a mut Vec<Value>>, String> {
    match doc.get_mut(key) {
        None => Ok(None),
        Some(Value::Array(a)) => Ok(Some(a)),
        Some(_) => Err(format!("`{key}` is not an array")),
    }
}

/// Turn a v1 scalar (number or string) into a v2 expression string.
fn to_expr(v: &Value) -> Result<String, String> {
    match v {
        Value::Number(n) => Ok(n.to_string()),
        Value::String(s) => Ok(s.clone()),
        other => Err(format!("expected number or expression, found {other}")),
    }
}

/// Replace identifier `from` with `to` in an expression, respecting identifier
/// boundaries (so `plate.x` does not match inside `baseplate.x`).
pub fn rename_ident(expr: &str, from: &str, to: &str) -> String {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let mut out = String::with_capacity(expr.len());
    let mut i = 0;
    while i < expr.len() {
        let before_ok = i == 0 || !is_ident(expr[..i].chars().next_back().unwrap_or(' '));
        if before_ok && expr[i..].starts_with(from) {
            let after = expr[i + from.len()..].chars().next();
            if after.is_none_or(|c| !is_ident(c)) {
                out.push_str(to);
                i += from.len();
                continue;
            }
        }
        // advance one UTF-8 char
        let ch_len = expr[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&expr[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn migrate_v1_to_v2(doc: &mut Value) -> Result<(), String> {
    let mut next_id = doc
        .get("next_id")
        .and_then(Value::as_u64)
        .ok_or("missing `next_id`")?;
    let mut renames: Vec<(String, String)> = Vec::new();

    // Parameters: value -> expr, and split 2-vectors.
    if let Some(params) = arr_mut(doc, "parameters")? {
        let mut out = Vec::with_capacity(params.len());
        for mut p in params.drain(..) {
            let po = obj_mut(&mut p, "parameter")?;
            let value = po.remove("value").ok_or("parameter without `value`")?;
            match value {
                Value::Array(xy) if xy.len() == 2 => {
                    let name = po
                        .get("name")
                        .and_then(Value::as_str)
                        .ok_or("parameter without name")?
                        .to_owned();
                    for (axis, comp) in ["x", "y"].into_iter().zip(xy.iter()) {
                        let mut q = po.clone(); // keeps unknown fields on both halves
                        let new_name = format!("{name}_{axis}");
                        q.insert("name".into(), json!(new_name));
                        // The X half keeps the original ID so external references stay valid.
                        if axis == "y" {
                            q.insert("id".into(), json!(format!("p{next_id}")));
                            next_id += 1;
                        }
                        q.insert("expr".into(), json!(to_expr(comp)?));
                        renames.push((format!("{name}.{axis}"), new_name));
                        out.push(Value::Object(q));
                    }
                }
                Value::Array(_) => return Err("only 2-vector parameters can be split".into()),
                scalar => {
                    po.insert("expr".into(), json!(to_expr(&scalar)?));
                    out.push(p);
                }
            }
        }
        *params = out;
    }

    let rewrite = |s: &str| {
        renames
            .iter()
            .fold(s.to_owned(), |acc, (f, t)| rename_ident(&acc, f, t))
    };

    if let Some(params) = arr_mut(doc, "parameters")? {
        for p in params {
            if let Some(Value::String(e)) = p.get_mut("expr") {
                *e = rewrite(e);
            }
        }
    }

    // Features: extrude.length -> extrude.distance; rewrite expressions.
    if let Some(features) = arr_mut(doc, "features")? {
        for f in features {
            let op = f.get_mut("op").ok_or("feature without `op`")?;
            let op = obj_mut(op, "feature op")?;
            if op.get("type").and_then(Value::as_str) == Some("extrude")
                && let Some(len) = op.remove("length")
            {
                op.insert("distance".into(), json!(rewrite(&to_expr(&len)?)));
            }
            if let Some(r) = op.get("radius") {
                let r = rewrite(&to_expr(r)?);
                op.insert("radius".into(), json!(r));
            }
        }
    }

    // Constraint values become expression strings too.
    if let Some(sketches) = arr_mut(doc, "sketches")? {
        for s in sketches {
            if let Some(cs) = arr_mut(s, "constraints")? {
                for c in cs {
                    let co = obj_mut(c, "constraint")?;
                    if let Some(v) = co.get("value") {
                        let v = rewrite(&to_expr(v)?);
                        co.insert("value".into(), json!(v));
                    }
                }
            }
        }
    }

    set(doc, "next_id", json!(next_id))
}
