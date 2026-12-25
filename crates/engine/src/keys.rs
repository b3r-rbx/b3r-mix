//! The keys and mouse buttons that can open or close the mic.
//!
//! They are only looked at, never taken away, so that a game gets them too.

/// The number that Windows has for a key. Its name is the one that browsers use, such as
/// `KeyV`, or `Mouse4` for a button on the mouse.
pub fn code(name: &str) -> Option<u16> {
    let (kind, digits) = name.split_at(name.trim_end_matches(|c: char| c.is_ascii_digit()).len());
    if let Ok(number) = digits.parse::<u16>() {
        return match (kind, number) {
            ("Digit", 0..=9) => Some(0x30 + number),
            ("Numpad", 0..=9) => Some(0x60 + number),
            ("F", 1..=24) => Some(0x70 + number - 1),
            ("Mouse", 3..=5) => Some(0x04 + number - 3),
            _ => None,
        };
    }
    if let Some(letter) = name.strip_prefix("Key") {
        return match letter.as_bytes() {
            [letter @ b'A'..=b'Z'] => Some((*letter).into()),
            _ => None,
        };
    }
    Some(match name {
        "Tab" => 0x09,
        "Pause" => 0x13,
        "CapsLock" => 0x14,
        "Space" => 0x20,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "ArrowLeft" => 0x25,
        "ArrowUp" => 0x26,
        "ArrowRight" => 0x27,
        "ArrowDown" => 0x28,
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "NumpadMultiply" => 0x6A,
        "NumpadAdd" => 0x6B,
        "NumpadSubtract" => 0x6D,
        "NumpadDecimal" => 0x6E,
        "NumpadDivide" => 0x6F,
        "ScrollLock" => 0x91,
        "ShiftLeft" => 0xA0,
        "ShiftRight" => 0xA1,
        "ControlLeft" => 0xA2,
        "ControlRight" => 0xA3,
        "AltLeft" => 0xA4,
        "AltRight" => 0xA5,
        "Semicolon" => 0xBA,
        "Equal" => 0xBB,
        "Comma" => 0xBC,
        "Minus" => 0xBD,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        "Backquote" => 0xC0,
        "BracketLeft" => 0xDB,
        "Backslash" => 0xDC,
        "BracketRight" => 0xDD,
        "Quote" => 0xDE,
        "IntlBackslash" => 0xE2,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::code;

    #[test]
    fn keys_have_the_numbers_of_windows() {
        let known = [
            ("KeyV", 0x56),
            ("Digit1", 0x31),
            ("Numpad0", 0x60),
            ("F1", 0x70),
            ("F13", 0x7C),
            ("Mouse4", 0x05),
            ("CapsLock", 0x14),
        ];
        for (name, number) in known {
            assert_eq!(code(name), Some(number), "{name}");
        }
        for name in ["", "F25", "F0", "Mouse1", "KeyVV", "Key", "Enter", "MetaLeft", "Digit"] {
            assert_eq!(code(name), None, "{name}");
        }
    }
}
