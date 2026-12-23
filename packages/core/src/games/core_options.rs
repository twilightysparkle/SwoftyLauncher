//! The options of a game's own core and of its addons: written like an addon's options in its manifest, kept in the
//! data folder, and listed by the launcher in the game's Library.

use serde_json::Value;
use swofty_addon::manifest::{Choice, OptionType};

use crate::{Error, Result};

/// One of a core's options with the value the next build uses.
#[derive(Debug, Clone, PartialEq)]
pub struct CoreOption {
    pub id: String,
    pub kind: OptionType,
    pub label: String,
    pub description: Option<String>,
    pub default: Value,
    /// The player's value where set, the default otherwise.
    pub value: Value,
    /// A choice's values.
    pub values: Vec<Choice>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    /// Kept off the launcher's settings; the value still reaches the addon.
    pub hidden: bool,
}

/// One value an option can take, with the text that shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub value: Value,
    pub text: String,
}

impl CoreOption {
    /// The option a manifest's option object `o` describes, with `value` when the player set one; `None` when it has
    /// no id, no type the launcher knows or no default.
    pub fn from_manifest(o: &Value, value: Option<&Value>) -> Option<Self> {
        let id = o.get("id")?.as_str()?.to_owned();
        let kind: OptionType = serde_json::from_value(o.get("type")?.clone()).ok()?;
        if kind.is_button() {
            return None;
        }
        let default = o.get("default")?.clone();
        let text = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_owned);
        let number = |k: &str| o.get(k).and_then(Value::as_f64);
        let values = o
            .get("values")
            .and_then(|v| serde_json::from_value::<Vec<Choice>>(v.clone()).ok())
            .unwrap_or_default();
        let mut option = Self {
            label: text("label").unwrap_or_else(|| id.clone()),
            id,
            kind,
            description: text("description"),
            value: default.clone(),
            default,
            values,
            min: number("min"),
            max: number("max"),
            step: number("step"),
            hidden: o.get("hidden").and_then(Value::as_bool).unwrap_or(false),
        };
        if let Some(v) = value.filter(|v| option.check(v).is_ok()) {
            option.value = v.clone();
        }
        Some(option)
    }

    /// Whether the option can take `value`: a toggle a bool, a choice one of its values, a slider a number in its
    /// range, a text any string.
    pub fn check(&self, value: &Value) -> Result<()> {
        let fits = match self.kind {
            OptionType::Toggle => value.is_boolean(),
            OptionType::Choice => value
                .as_str()
                .is_some_and(|v| self.values.iter().any(|c| c.value == v)),
            OptionType::Slider => value
                .as_f64()
                .is_some_and(|n| self.min.is_none_or(|min| n >= min) && self.max.is_none_or(|max| n <= max)),
            OptionType::Text => value.is_string(),
            OptionType::Keybind | OptionType::Action => false,
        };
        match fits {
            true => Ok(()),
            false => Err(Error::Other(format!("{} can't be {value}", self.label))),
        }
    }

    /// The values a choice or a slider offers, in order; a toggle and a text offer none.
    pub fn states(&self) -> Vec<State> {
        match self.kind {
            OptionType::Toggle | OptionType::Text | OptionType::Keybind | OptionType::Action => Vec::new(),
            OptionType::Choice => self
                .values
                .iter()
                .map(|c| State {
                    value: Value::String(c.value.clone()),
                    text: c.label.clone().unwrap_or_else(|| c.value.clone()),
                })
                .collect(),
            OptionType::Slider => {
                let (Some(min), Some(max)) = (self.min, self.max) else {
                    return Vec::new();
                };
                let step = self.step.filter(|s| *s > 0.).unwrap_or(1.);
                let count = (((max - min) / step).floor() as usize).min(200);
                (0..=count)
                    .map(|i| {
                        let n = min + step * i as f64;
                        let value = serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number);
                        State {
                            text: number_text(n),
                            value,
                        }
                    })
                    .collect()
            }
        }
    }

    /// The text that shows `value`: a choice's label, a number without a needless `.0`.
    pub fn text(&self, value: &Value) -> String {
        match value {
            Value::String(s) => self
                .values
                .iter()
                .find(|c| &c.value == s)
                .and_then(|c| c.label.clone())
                .unwrap_or_else(|| s.clone()),
            Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), number_text),
            other => other.to_string(),
        }
    }
}

fn number_text(n: f64) -> String {
    if n.fract() == 0. && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_manifest_option_reads_with_the_players_value_when_it_fits() {
        let o = json!({"id": "tower", "type": "toggle", "label": "Timing tower",
            "description": "Shows the tower.", "default": true, "multiplayer": "cosmetic"});
        let off = CoreOption::from_manifest(&o, Some(&json!(false))).unwrap();
        assert_eq!(off.label, "Timing tower");
        assert_eq!(off.kind, OptionType::Toggle);
        assert_eq!(
            (off.default.clone(), off.value.clone()),
            (json!(true), json!(false))
        );
        let junk = CoreOption::from_manifest(&o, Some(&json!("yes"))).unwrap();
        assert_eq!(junk.value, json!(true));
        assert!(junk.check(&json!(1)).is_err());
        assert!(
            CoreOption::from_manifest(&json!({"id": "x", "type": "colour", "default": 1}), None).is_none()
        );
    }

    #[test]
    fn a_text_takes_any_string_and_hides_when_asked() {
        let o = json!({"id": "bridge", "type": "text", "default": "", "hidden": true});
        let text = CoreOption::from_manifest(&o, Some(&json!("http://127.0.0.1:47990/swofty/f1m/s/options")))
            .unwrap();
        assert_eq!(text.kind, OptionType::Text);
        assert!(text.hidden);
        assert_eq!(text.value, json!("http://127.0.0.1:47990/swofty/f1m/s/options"));
        assert!(text.check(&json!("")).is_ok() && text.check(&json!("anything at all")).is_ok());
        assert!(text.check(&json!(1)).is_err() && text.check(&json!(true)).is_err());
        assert!(text.states().is_empty());
        let shown =
            CoreOption::from_manifest(&json!({"id": "n", "type": "text", "default": "a"}), None).unwrap();
        assert!(!shown.hidden);
    }

    #[test]
    fn choices_and_sliders_list_their_states_and_refuse_what_they_cant_take() {
        let choice = CoreOption::from_manifest(
            &json!({"id": "c", "type": "choice", "default": "a", "values": ["a", {"value": "b", "label": "Bee"}]}),
            None,
        )
        .unwrap();
        let texts: Vec<String> = choice.states().into_iter().map(|s| s.text).collect();
        assert_eq!(texts, ["a", "Bee"]);
        assert_eq!(choice.text(&json!("b")), "Bee");
        assert!(choice.check(&json!("b")).is_ok() && choice.check(&json!("z")).is_err());
        let slider = CoreOption::from_manifest(
            &json!({"id": "s", "type": "slider", "default": 1, "min": 0, "max": 2, "step": 0.5}),
            None,
        )
        .unwrap();
        let texts: Vec<String> = slider.states().into_iter().map(|s| s.text).collect();
        assert_eq!(texts, ["0", "0.5", "1", "1.5", "2"]);
        assert!(slider.check(&json!(1.5)).is_ok() && slider.check(&json!(3)).is_err());
    }
}
