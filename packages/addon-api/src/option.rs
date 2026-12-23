use serde_json::Value;

use crate::manifest::{AddonOption, OptionType};

mod keybind;
mod visibility;
pub use keybind::{MAX_KEYBINDS, keybind_states};
pub use visibility::{MAX_VISIBILITY_DEPTH, VisibilityTest, VisibleWhen, visibility_tests};

pub const MAX_ID_LEN: usize = 40;
const MAX_SECTION_LEN: usize = 40;
pub const MAX_SLIDER_STEPS: usize = 100;
pub const MAX_CHOICES: usize = 32;
pub const MAX_ACTIONS: usize = 16;

pub fn valid_option_id(id: &str) -> bool {
    id.len() <= MAX_ID_LEN
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub value: Value,
    pub text: String,
}

struct Grid {
    min: f64,
    step: f64,
    steps: usize,
    integer: bool,
    decimals: usize,
}

fn decimals(x: f64) -> usize {
    format!("{x}").split_once('.').map_or(0, |(_, f)| f.len())
}

impl Grid {
    fn value(&self, k: usize) -> f64 {
        let v = self.min + k as f64 * self.step;
        if self.integer {
            return v.round();
        }
        let scale = 10f64.powi(self.decimals as i32);
        (v * scale).round() / scale
    }

    fn json(&self, v: f64) -> Value {
        if self.integer {
            Value::from(v as i64)
        } else {
            serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number)
        }
    }

    fn text(&self, v: f64) -> String {
        if self.integer {
            format!("{}", v as i64)
        } else {
            format!("{v:.*}", self.decimals)
        }
    }
}

impl AddonOption {
    pub fn title(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.id)
    }

    pub(crate) fn validate(&self) -> std::result::Result<(), String> {
        if !valid_option_id(&self.id) {
            return Err(format!(
                "id must match [a-z][a-z0-9_]* and be at most {MAX_ID_LEN} characters"
            ));
        }
        if self.id == "addon" {
            return Err("the id addon is reserved: an op's when.addon names addons".into());
        }
        if let Some(section) = &self.section {
            if section.trim().is_empty() || section.chars().any(char::is_control) {
                return Err("section must be a non-empty, single-line heading".into());
            }
            if section.chars().count() > MAX_SECTION_LEN {
                return Err(format!("section must be at most {MAX_SECTION_LEN} characters"));
            }
        }
        if !self.needs.is_empty() && self.kind != OptionType::Toggle {
            return Err("needs is only for a toggle".into());
        }
        if self.in_session && (self.binds != crate::manifest::Binds::Native || self.hidden) {
            return Err("in_session requires a visible native option".into());
        }
        let range = self.min.is_some() || self.max.is_some() || self.step.is_some();
        match self.kind {
            OptionType::Action => {
                if self.binds != crate::manifest::Binds::Native || self.hidden || self.visible_when.is_never()
                {
                    return Err("an action needs binds native and a visible row".into());
                }
                if !self.default.is_null() || range || !self.values.is_empty() || self.multiplayer.is_some() {
                    return Err("an action takes no default, range, values or multiplayer flag".into());
                }
            }
            OptionType::Keybind => {
                if self.binds != crate::manifest::Binds::Native || range || !self.values.is_empty() {
                    return Err("a keybind needs binds native and takes no values, min, max or step".into());
                }
                if self.index(&self.default).is_none() {
                    return Err(format!("unknown keybind default {}", self.default));
                }
            }
            OptionType::Toggle => {
                if range || !self.values.is_empty() {
                    return Err("a toggle takes no values, min, max or step".into());
                }
                if !self.default.is_boolean() {
                    return Err("default must be true or false".into());
                }
            }
            OptionType::Slider => {
                if !self.values.is_empty() {
                    return Err("a slider takes min, max and step, not values".into());
                }
                self.grid()?;
                if self.index(&self.default).is_none() {
                    return Err(format!("default {} is not on the slider's grid", self.default));
                }
            }
            OptionType::Text => {
                return Err(
                    "a text option is for F1 Manager 24 addons: F1 25 addons use toggle, slider, choice, keybind or action"
                        .into(),
                );
            }
            OptionType::Choice => {
                if range {
                    return Err("a choice takes values, not min, max or step".into());
                }
                if self.values.is_empty() || self.values.len() > MAX_CHOICES {
                    return Err(format!("a choice needs 1 to {MAX_CHOICES} values"));
                }
                for (i, c) in self.values.iter().enumerate() {
                    if c.value.is_empty() {
                        return Err("choice values must not be empty".into());
                    }
                    if self.values[..i].iter().any(|d| d.value == c.value) {
                        return Err(format!("value {} is listed twice", c.value));
                    }
                }
                if self.index(&self.default).is_none() {
                    return Err(format!("default {} is not one of the values", self.default));
                }
            }
        }
        Ok(())
    }

    fn grid(&self) -> std::result::Result<Grid, String> {
        let (Some(min), Some(max), Some(step)) = (self.min, self.max, self.step) else {
            return Err("a slider needs min, max and step".into());
        };
        if !(min.is_finite() && max.is_finite() && step.is_finite()) || min >= max || step <= 0.0 {
            return Err("a slider needs min < max and step > 0".into());
        }
        let span = (max - min) / step;
        let steps = span.round();
        if (span - steps).abs() > 1e-6 {
            return Err("max - min must be a whole number of steps".into());
        }
        if steps > MAX_SLIDER_STEPS as f64 {
            return Err(format!("a slider has at most {MAX_SLIDER_STEPS} steps"));
        }
        Ok(Grid {
            min,
            step,
            steps: steps as usize,
            integer: [min, max, step].iter().all(|v| v.fract() == 0.0),
            decimals: decimals(step).max(decimals(min)),
        })
    }

    pub fn range(&self) -> Option<(f64, f64, f64)> {
        self.grid().ok().map(|g| (g.min, g.value(g.steps), g.step))
    }

    pub fn states(&self) -> Vec<State> {
        match self.kind {
            OptionType::Toggle => vec![
                State {
                    value: false.into(),
                    text: "OFF".into(),
                },
                State {
                    value: true.into(),
                    text: "ON".into(),
                },
            ],
            OptionType::Slider => {
                let Ok(g) = self.grid() else {
                    return Vec::new();
                };
                (0..=g.steps)
                    .map(|k| {
                        let v = g.value(k);
                        State {
                            value: g.json(v),
                            text: g.text(v),
                        }
                    })
                    .collect()
            }
            OptionType::Choice => self
                .values
                .iter()
                .map(|c| State {
                    value: c.value.clone().into(),
                    text: c.label.clone().unwrap_or_else(|| c.value.clone()),
                })
                .collect(),
            OptionType::Text | OptionType::Action => Vec::new(),
            OptionType::Keybind => keybind_states().to_vec(),
        }
    }

    pub fn index(&self, v: &Value) -> Option<usize> {
        match self.kind {
            OptionType::Toggle => v.as_bool().map(usize::from),
            OptionType::Slider => {
                let g = self.grid().ok()?;
                let x = v.as_f64()?;
                let k = ((x - g.min) / g.step).round();
                let ok = k >= 0.0 && k <= g.steps as f64 && (g.value(k as usize) - x).abs() <= g.step * 1e-6;
                ok.then_some(k as usize)
            }
            OptionType::Choice => {
                let s = v.as_str()?;
                self.values.iter().position(|c| c.value == s)
            }
            OptionType::Text => v.is_string().then_some(0),
            OptionType::Action => None,
            OptionType::Keybind => keybind_states().iter().position(|s| s.value == *v),
        }
    }

    pub fn normalise(&self, v: &Value) -> Option<Value> {
        let i = self.index(v)?;
        match self.kind {
            OptionType::Toggle => Some(Value::Bool(i == 1)),
            OptionType::Slider => self.grid().ok().map(|g| g.json(g.value(i))),
            OptionType::Choice => Some(Value::String(self.values[i].value.clone())),
            OptionType::Text | OptionType::Keybind => Some(v.clone()),
            OptionType::Action => None,
        }
    }

    pub fn default_value(&self) -> Value {
        self.normalise(&self.default)
            .unwrap_or_else(|| self.default.clone())
    }

    pub fn text(&self, v: &Value) -> String {
        match (self.kind, self.index(v)) {
            (OptionType::Action, _) => String::new(),
            (OptionType::Text, _) => v.as_str().map_or_else(|| v.to_string(), str::to_owned),
            (OptionType::Toggle, Some(i)) => (if i == 1 { "On" } else { "Off" }).into(),
            (OptionType::Keybind, Some(i)) => keybind_states()[i].text.clone(),
            (_, Some(i)) => self.states().swap_remove(i).text,
            (_, None) => v.to_string(),
        }
    }

    pub fn placeholder(&self, v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            _ => self.text(v),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::manifest::{AddonOption, OptionType};

    fn text() -> AddonOption {
        serde_json::from_value(json!({
            "id": "bridge", "type": "text", "default": "", "binds": "native", "hidden": true
        }))
        .unwrap()
    }

    #[test]
    fn option_sections_are_optional_single_line_headings() {
        let mut value = json!({"id":"tint", "type":"toggle", "binds":"native", "default":true});
        let legacy: AddonOption = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(legacy).unwrap(), value);
        value["section"] = "Display".into();
        let grouped: AddonOption = serde_json::from_value(value.clone()).unwrap();
        assert!(grouped.validate().is_ok());
        assert_eq!(serde_json::to_value(grouped).unwrap(), value);
        for invalid in ["", "   ", "one\ntwo"] {
            value["section"] = invalid.into();
            let bad: AddonOption = serde_json::from_value(value.clone()).unwrap();
            assert!(bad.validate().is_err());
        }
    }

    #[test]
    fn section_titles_allow_forty_characters_including_multibyte_text() {
        let mut option: AddonOption = serde_json::from_value(json!({
            "id": "tint", "type": "toggle", "binds": "native", "default": true,
            "section": "雨".repeat(40)
        }))
        .unwrap();
        assert!(option.validate().is_ok());
        option.section = Some("雨".repeat(41));
        assert!(option.validate().unwrap_err().contains("40"));
    }

    #[test]
    fn in_session_requires_a_visible_native_option() {
        let mut value = json!({"id":"tint", "type":"toggle", "binds":"native", "default":true});
        let legacy: AddonOption = serde_json::from_value(value.clone()).unwrap();
        assert!(!legacy.in_session);
        value["in_session"] = true.into();
        let live: AddonOption = serde_json::from_value(value.clone()).unwrap();
        assert!(live.in_session);
        assert!(live.validate().is_ok());
        value["binds"] = "db".into();
        let database: AddonOption = serde_json::from_value(value.clone()).unwrap();
        assert!(database.validate().is_err());
        value["binds"] = "native".into();
        value["hidden"] = true.into();
        let hidden: AddonOption = serde_json::from_value(value).unwrap();
        assert!(hidden.validate().is_err());
    }

    #[test]
    fn a_text_option_reads_as_a_string_and_is_refused_in_an_f1_25_manifest() {
        let o = text();
        assert_eq!(o.kind, OptionType::Text);
        assert!(o.validate().unwrap_err().contains("F1 Manager 24"));
        assert!(o.states().is_empty());
        assert_eq!(o.index(&json!("a")), Some(0));
        assert_eq!(o.index(&json!(1)), None);
        assert_eq!(o.normalise(&json!("a")), Some(json!("a")));
        assert_eq!(o.text(&json!("http://x")), "http://x");
        assert_eq!(o.default_value(), json!(""));
    }
}
