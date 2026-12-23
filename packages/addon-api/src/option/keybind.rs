use std::sync::LazyLock;

use super::State;

pub const MAX_KEYBINDS: usize = 32;

/// One vocabulary for validation, profile round trips, both pickers and game
/// capture. The plugin receives the token through the existing choice API.
pub fn keybind_states() -> &'static [State] {
    static STATES: LazyLock<Vec<State>> = LazyLock::new(|| {
        let mut states = Vec::new();
        let mut add = |value: &str, text: &str| {
            states.push(State {
                value: value.into(),
                text: text.into(),
            })
        };
        for (value, label) in [
            ("none", "Unassigned"),
            ("mouse.left", "Left click"),
            ("mouse.right", "Right click"),
            ("mouse.middle", "Middle click"),
            ("mouse.x1", "Mouse 4"),
            ("mouse.x2", "Mouse 5"),
            ("wheel.up", "Wheel up"),
            ("wheel.down", "Wheel down"),
            ("pad.a", "Pad A"),
            ("pad.b", "Pad B"),
            ("pad.x", "Pad X"),
            ("pad.y", "Pad Y"),
            ("pad.lb", "Pad LB"),
            ("pad.rb", "Pad RB"),
            ("pad.lt", "Pad LT"),
            ("pad.rt", "Pad RT"),
            ("pad.up", "D-pad up"),
            ("pad.down", "D-pad down"),
            ("pad.left", "D-pad left"),
            ("pad.right", "D-pad right"),
            ("pad.ls", "Left stick click"),
            ("pad.rs", "Right stick click"),
            ("pad.start", "Pad Start"),
            ("pad.back", "Pad Back"),
        ] {
            add(value, label);
        }
        let mut key = |vk: u8, label: &str| add(&format!("key.{vk}"), label);
        for vk in (b'0'..=b'9').chain(b'A'..=b'Z') {
            key(vk, &char::from(vk).to_string());
        }
        for (vk, label) in [
            (9, "Tab"),
            (13, "Enter"),
            (16, "Shift"),
            (17, "Ctrl"),
            (18, "Alt"),
            (19, "Pause"),
            (20, "Caps Lock"),
            (32, "Space"),
            (33, "Page Up"),
            (34, "Page Down"),
            (35, "End"),
            (36, "Home"),
            (37, "Left"),
            (38, "Up"),
            (39, "Right"),
            (40, "Down"),
            (44, "Print Screen"),
            (45, "Insert"),
            (93, "Menu"),
            (106, "Numpad *"),
            (107, "Numpad +"),
            (109, "Numpad -"),
            (110, "Numpad ."),
            (111, "Numpad /"),
            (144, "Num Lock"),
            (145, "Scroll Lock"),
            (186, ";"),
            (187, "="),
            (188, ","),
            (189, "-"),
            (190, "."),
            (191, "/"),
            (192, "`"),
            (219, "["),
            (220, "\\"),
            (221, "]"),
            (222, "'"),
            (226, "OEM 102"),
        ] {
            key(vk, label);
        }
        for i in 0..10 {
            key(96 + i, &format!("Numpad {i}"));
        }
        for i in 1..=24 {
            key(111 + i, &format!("F{i}"));
        }
        states
    });
    &STATES
}
