//! The JSON Schema subset the std lib's registry schemas are written in, checked at build time: `type`,
//! `properties`, `required`, `additionalProperties`, `minProperties`, `items`, `enum`, `const`, `minimum`, `maximum`,
//! `minLength`, `maxLength`, `minItems`, `maxItems`, `pattern`, `oneOf`, `anyOf`, `allOf`, `not`,
//! `if`/`then`/`else` and `$ref` to the schema's own `#/$defs/<name>`. Other keywords (`title`, `description`, `default`, `examples`, `x-target`, ...) are not
//! checks.

use serde_json::{Map, Value};

/// The first way `value` breaks `schema`, naming the field: `laps: 50.5 is not an integer`.
pub fn check(schema: &Value, value: &Value) -> Result<(), String> {
    Checker {
        root: schema,
        depth: 0,
    }
    .node(schema, value, "")
}

struct Checker<'a> {
    root: &'a Value,
    depth: usize,
}

fn at(path: &str) -> String {
    match path.is_empty() {
        true => "the record's data".into(),
        false => path.to_owned(),
    }
}

fn join(path: &str, field: &str) -> String {
    match path.is_empty() {
        true => field.to_owned(),
        false => format!("{path}.{field}"),
    }
}

fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "an integer",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

fn is_type(v: &Value, t: &str) -> bool {
    match t {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "integer" => v.as_f64().is_some_and(|f| f.fract() == 0.0),
        "number" => v.is_number(),
        "string" => v.is_string(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => true,
    }
}

fn shown(v: &Value) -> String {
    let s = v.to_string();
    match s.chars().count() > 40 {
        true => format!("{}...", s.chars().take(40).collect::<String>()),
        false => s,
    }
}

impl Checker<'_> {
    fn resolve<'s>(&self, schema: &'s Value) -> Result<&'s Value, String>
    where
        Self: 's,
    {
        let Some(r) = schema.get("$ref").and_then(Value::as_str) else {
            return Ok(schema);
        };
        r.strip_prefix("#/$defs/")
            .and_then(|name| self.root.get("$defs")?.get(name))
            .ok_or_else(|| format!("the schema's {r} is not one of its $defs"))
    }

    fn node(&mut self, schema: &Value, v: &Value, path: &str) -> Result<(), String> {
        self.depth += 1;
        if self.depth > 64 {
            return Err(format!("{}: the schema nests too deep", at(path)));
        }
        let result = self.node_inner(schema, v, path);
        self.depth -= 1;
        result
    }

    fn node_inner(&mut self, schema: &Value, v: &Value, path: &str) -> Result<(), String> {
        let schema = match schema {
            Value::Bool(true) => return Ok(()),
            Value::Bool(false) => return Err(format!("{} is not allowed", at(path))),
            s => self.resolve(s)?,
        };
        let Some(s) = schema.as_object() else {
            return Ok(());
        };
        if let Some(t) = s.get("type") {
            let types: Vec<&str> = match t {
                Value::String(t) => vec![t.as_str()],
                Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            if !types.is_empty() && !types.iter().any(|t| is_type(v, t)) {
                return Err(format!(
                    "{} is {}, not {}",
                    at(path),
                    type_name(v),
                    types.join(" or ")
                ));
            }
        }
        if let Some(c) = s.get("const")
            && c != v
        {
            return Err(format!("{} must be {}", at(path), shown(c)));
        }
        if let Some(Value::Array(options)) = s.get("enum")
            && !options.contains(v)
        {
            let list: Vec<String> = options.iter().map(shown).collect();
            return Err(format!(
                "{} is {}, not one of {}",
                at(path),
                shown(v),
                list.join(", ")
            ));
        }
        self.number(s, v, path)?;
        self.string(s, v, path)?;
        if let Value::Array(items) = v {
            self.array(s, items, path)?;
        }
        if let Value::Object(fields) = v {
            self.object(s, fields, path)?;
        }
        if let Some(not) = s.get("not")
            && self.node(not, v, path).is_ok()
        {
            return Err(format!(
                "{} is {}, which this registry doesn't allow",
                at(path),
                shown(v)
            ));
        }
        if let Some(cond) = s.get("if") {
            let branch = match self.node(cond, v, path).is_ok() {
                true => s.get("then"),
                false => s.get("else"),
            };
            if let Some(branch) = branch {
                self.node(branch, v, path)?;
            }
        }
        if let Some(Value::Array(all)) = s.get("allOf") {
            for sub in all {
                self.node(sub, v, path)?;
            }
        }
        if let Some(Value::Array(any)) = s.get("anyOf") {
            let mut first = None;
            for sub in any {
                match self.node(sub, v, path) {
                    Ok(()) => {
                        first = None;
                        break;
                    }
                    Err(e) => {
                        first.get_or_insert(e);
                    }
                }
            }
            if let Some(e) = first {
                return Err(e);
            }
        }
        if let Some(Value::Array(one)) = s.get("oneOf") {
            let mut errors = Vec::new();
            let passing = one
                .iter()
                .filter(|sub| match self.node(sub, v, path) {
                    Ok(()) => true,
                    Err(e) => {
                        errors.push(e);
                        false
                    }
                })
                .count();
            match passing {
                1 => {}
                0 => {
                    return Err(match errors.len() {
                        1 => errors.remove(0),
                        _ => format!(
                            "{} matches none of its {} forms ({})",
                            at(path),
                            one.len(),
                            errors.join("; ")
                        ),
                    });
                }
                _ => return Err(format!("{} matches more than one of its forms", at(path))),
            }
        }
        Ok(())
    }

    fn number(&self, s: &Map<String, Value>, v: &Value, path: &str) -> Result<(), String> {
        let Some(n) = v.as_f64() else {
            return Ok(());
        };
        if let Some(min) = s.get("minimum").and_then(Value::as_f64)
            && n < min
        {
            return Err(format!("{} is {n}, less than {min}", at(path)));
        }
        if let Some(max) = s.get("maximum").and_then(Value::as_f64)
            && n > max
        {
            return Err(format!("{} is {n}, more than {max}", at(path)));
        }
        Ok(())
    }

    fn string(&self, s: &Map<String, Value>, v: &Value, path: &str) -> Result<(), String> {
        let Some(text) = v.as_str() else {
            return Ok(());
        };
        let len = text.chars().count() as u64;
        if let Some(min) = s.get("minLength").and_then(Value::as_u64)
            && len < min
        {
            return Err(format!("{} is shorter than {min} characters", at(path)));
        }
        if let Some(max) = s.get("maxLength").and_then(Value::as_u64)
            && len > max
        {
            return Err(format!("{} is longer than {max} characters", at(path)));
        }
        if let Some(p) = s.get("pattern").and_then(Value::as_str) {
            let re =
                regex::Regex::new(p).map_err(|e| format!("the schema's pattern {p} is not valid: {e}"))?;
            if !re.is_match(text) {
                return Err(format!("{} is {}, which doesn't match {p}", at(path), shown(v)));
            }
        }
        Ok(())
    }

    fn array(&mut self, s: &Map<String, Value>, items: &[Value], path: &str) -> Result<(), String> {
        let n = items.len() as u64;
        if let Some(min) = s.get("minItems").and_then(Value::as_u64)
            && n < min
        {
            return Err(format!("{} has {n} items, fewer than {min}", at(path)));
        }
        if let Some(max) = s.get("maxItems").and_then(Value::as_u64)
            && n > max
        {
            return Err(format!("{} has {n} items, more than {max}", at(path)));
        }
        if let Some(item) = s.get("items") {
            for (i, v) in items.iter().enumerate() {
                self.node(item, v, &format!("{}[{i}]", at(path)))?;
            }
        }
        Ok(())
    }

    fn object(
        &mut self,
        s: &Map<String, Value>,
        fields: &Map<String, Value>,
        path: &str,
    ) -> Result<(), String> {
        if let Some(min) = s.get("minProperties").and_then(Value::as_u64)
            && (fields.len() as u64) < min
        {
            return Err(format!(
                "{} has {} fields, fewer than {min}",
                at(path),
                fields.len()
            ));
        }
        if let Some(Value::Array(required)) = s.get("required") {
            for r in required.iter().filter_map(Value::as_str) {
                if !fields.contains_key(r) {
                    return Err(format!("{} is missing", join(path, r)));
                }
            }
        }
        let props = s.get("properties").and_then(Value::as_object);
        for (name, v) in fields {
            match props.and_then(|p| p.get(name)) {
                Some(sub) => self.node(sub, v, &join(path, name))?,
                None => match s.get("additionalProperties") {
                    Some(Value::Bool(false)) => {
                        return Err(format!("{} is not a field this registry has", join(path, name)));
                    }
                    Some(sub @ Value::Object(_)) => self.node(sub, v, &join(path, name))?,
                    _ => {}
                },
            }
        }
        Ok(())
    }
}
