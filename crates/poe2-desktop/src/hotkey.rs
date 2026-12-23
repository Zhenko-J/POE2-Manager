//! The keys that work while the game is in front (ADR-0014).
//!
//! The key that checks an item makes the app send Ctrl+C to the game, so the key held with it
//! matters: with Ctrl, only "C" is sent; with Shift, Shift is released (virtually) and then
//! Ctrl+C is sent, otherwise the game would receive Ctrl+Shift+C. The other keys only start
//! something in the app, or write one command once every key is released: more are accepted.
//!
//! Key names are those of the library: "backquote" is `VK_OEM_3`, "`" on QWERTY but "ù" on
//! AZERTY, where the key left of 1 is `quote`.

use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut};

use crate::win;

/// Keys whose "Ctrl+key" has a meaning for the whole system (copy, paste…) or which
/// is the injected key: registering them would break the user's clipboard or
/// make the Ctrl+C sent to the game re-trigger the hotkey.
const RESERVED_KEYS: [Code; 6] = [
    Code::KeyC,
    Code::KeyV,
    Code::KeyX,
    Code::KeyA,
    Code::KeyZ,
    Code::KeyY,
];

/// What is held with the key that checks an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Ctrl.
    Ctrl,
    /// Shift.
    Shift,
    /// Nothing: a function key alone.
    Nothing,
}

impl Held {
    /// What `shortcut` is held with.
    #[must_use]
    pub fn of(shortcut: &Shortcut) -> Self {
        if shortcut.mods.contains(Modifiers::CONTROL) {
            Self::Ctrl
        } else if shortcut.mods.contains(Modifiers::SHIFT) {
            Self::Shift
        } else {
            Self::Nothing
        }
    }
}

/// F1 to F12. Windows keeps F12 alone for debuggers.
fn is_function(code: Code) -> bool {
    matches!(
        code,
        Code::F1
            | Code::F2
            | Code::F3
            | Code::F4
            | Code::F5
            | Code::F6
            | Code::F7
            | Code::F8
            | Code::F9
            | Code::F10
            | Code::F11
            | Code::F12
    )
}

/// The library's name of the key left of 1 on this keyboard.
fn left_of_one() -> Option<Code> {
    match win::key_left_of_one() {
        0xC0 => Some(Code::Backquote),
        0xDE => Some(Code::Quote),
        0xDC => Some(Code::Backslash),
        _ => None,
    }
}

/// Key that checks an item until another one is chosen: Shift and the key left of 1, or a
/// function key on the keyboards (British, Swiss, Japanese…) where the library has no name for
/// it: Shift and another key would write "@" or "!".
#[must_use]
pub fn default_hotkey() -> String {
    left_of_one()
        .map_or_else(
            || Shortcut::new(None, Code::F6),
            |key| Shortcut::new(Some(Modifiers::SHIFT), key),
        )
        .into_string()
}

/// Reads the name of a key, whatever it is used for.
///
/// # Errors
///
/// This is not the name of a key.
pub fn parse(text: &str) -> Result<Shortcut, String> {
    text.parse()
        .map_err(|error| format!("invalid hotkey \"{text}\": {error}"))
}

/// Refuses what would take a key away from every program.
fn check_free(text: &str, shortcut: &Shortcut) -> Result<(), String> {
    let (mods, key) = (shortcut.mods, shortcut.key);
    // Any other key (letter, digit, punctuation, Insert/Delete, Space, Enter, arrows…) is used
    // for typing or for a system shortcut (Shift+Insert = paste).
    let may_shift = is_function(key) || key == Code::Backquote || left_of_one() == Some(key);
    if mods.is_empty() && (!is_function(key) || key == Code::F12) {
        return Err(format!(
            "hotkey \"{text}\" refused: alone, only F1 to F11 are accepted (the other keys are used for typing)"
        ));
    }
    if mods == Modifiers::SHIFT && !may_shift {
        return Err(format!(
            "hotkey \"{text}\" refused: with Shift alone only the key left of 1 and F1 to F12 are accepted (the other keys are used for typing and for system shortcuts)"
        ));
    }
    if mods == Modifiers::CONTROL && RESERVED_KEYS.contains(&key) {
        return Err(format!(
            "hotkey \"{text}\" refused: Ctrl+C, V, X, A, Z and Y are used for copy-paste and undo across the whole system"
        ));
    }
    Ok(())
}

/// Parses the key that checks an item.
///
/// # Errors
///
/// Invalid text, modifiers other than Ctrl alone or Shift alone, or a reserved key.
pub fn parse_hotkey(text: &str) -> Result<Shortcut, String> {
    let shortcut = parse(text)?;
    if !shortcut.mods.is_empty()
        && shortcut.mods != Modifiers::CONTROL
        && shortcut.mods != Modifiers::SHIFT
    {
        return Err(format!(
            "hotkey \"{text}\" refused: only \"ctrl+<key>\" and \"shift+<key>\" are accepted (the Ctrl+C sent to the game depends on it)"
        ));
    }
    check_free(text, &shortcut)?;
    Ok(shortcut)
}

/// Parses a key that sends no copy: Ctrl, Shift and Alt can be combined.
///
/// # Errors
///
/// Invalid text, the Windows key, or a key used by every program.
pub fn parse_free_hotkey(text: &str) -> Result<Shortcut, String> {
    let shortcut = parse(text)?;
    if shortcut.mods.contains(Modifiers::SUPER) {
        return Err(format!(
            "hotkey \"{text}\" refused: Windows keeps the shortcuts of its own key"
        ));
    }
    let system = [
        Code::F4,
        Code::Tab,
        Code::Escape,
        Code::Space,
        Code::Enter,
        Code::Delete,
    ];
    if shortcut.mods.contains(Modifiers::ALT) && system.contains(&shortcut.key) {
        return Err(format!(
            "hotkey \"{text}\" refused: Windows uses it to switch or close windows"
        ));
    }
    check_free(text, &shortcut)?;
    Ok(shortcut)
}

/// `Shift + ² (left of 1)`: the key as it is printed on this keyboard, and where it is when its
/// sign is small or looks like another one.
#[must_use]
pub fn label(shortcut: &Shortcut) -> String {
    let mut parts = Vec::new();
    for (modifier, name) in [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SHIFT, "Shift"),
    ] {
        if shortcut.mods.contains(modifier) {
            parts.push(name.to_owned());
        }
    }
    let key = shortcut.key.to_string();
    let printed = virtual_key(shortcut.key).and_then(win::printed_on_key);
    let place = printed
        .filter(|c| left_of_one() == Some(shortcut.key) && !c.is_alphabetic())
        .map_or("", |_| " (left of 1)");
    parts.push(printed.map_or_else(
        || key.trim_start_matches("Digit").to_owned(),
        |c| c.to_uppercase().to_string(),
    ));
    parts.join(" + ") + place
}

/// Windows' number of a key that writes a character.
fn virtual_key(code: Code) -> Option<u32> {
    let name = code.to_string();
    if let Some(letter) = name.strip_prefix("Key").filter(|rest| rest.len() == 1) {
        return letter.bytes().next().map(u32::from);
    }
    Some(match code {
        Code::Semicolon => 0xBA,
        Code::Equal => 0xBB,
        Code::Comma => 0xBC,
        Code::Minus => 0xBD,
        Code::Period => 0xBE,
        Code::Slash => 0xBF,
        Code::Backquote => 0xC0,
        Code::BracketLeft => 0xDB,
        Code::Backslash => 0xDC,
        Code::BracketRight => 0xDD,
        Code::Quote => 0xDE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ctrl_and_a_key() {
        assert!(parse_hotkey("ctrl+d").is_ok());
        assert!(parse_hotkey("CTRL+F5").is_ok());
    }

    #[test]
    fn the_default_key_is_valid_on_this_keyboard() {
        let shortcut = parse_hotkey(&default_hotkey()).expect("default");
        if left_of_one().is_some() {
            assert_eq!(Held::of(&shortcut), Held::Shift);
            assert!(label(&shortcut).starts_with("Shift + "), "{shortcut:?}");
        } else {
            assert_eq!(label(&shortcut), "F6");
        }
    }

    #[test]
    fn accepts_shift_and_the_key_left_of_1_or_a_function_key() {
        for text in ["shift+backquote", "SHIFT+`", "shift+f5"] {
            let shortcut = parse_hotkey(text).expect(text);
            assert_eq!(shortcut.mods, Modifiers::SHIFT, "{text}");
        }
        assert_eq!(
            parse_hotkey("shift+backquote").expect("ok").key,
            Code::Backquote
        );
    }

    #[test]
    fn accepts_a_function_key_alone_but_the_one_of_windows() {
        let shortcut = parse_hotkey("f6").expect("alone");
        assert_eq!(Held::of(&shortcut), Held::Nothing);
        assert_eq!(label(&shortcut), "F6");
        assert!(parse_hotkey("f12").is_err());
    }

    #[test]
    fn refuses_the_keys_of_copy_paste_and_undo() {
        for key in ["c", "v", "x", "a", "z", "y"] {
            let text = format!("ctrl+{key}");
            for error in [parse_hotkey(&text), parse_free_hotkey(&text)] {
                let error = error.expect_err(&text);
                assert!(error.contains("copy-paste"), "{text}: {error}");
            }
        }
    }

    #[test]
    fn refuses_shift_and_a_key_used_for_typing() {
        for text in [
            "shift+d",
            "shift+1",
            "shift+insert",
            "shift+space",
            "shift+comma",
            "shift+enter",
        ] {
            let error = parse_hotkey(text).expect_err(text);
            assert!(error.contains("F1 to F12"), "{text}: {error}");
            assert!(parse_free_hotkey(text).is_err(), "{text}");
        }
    }

    #[test]
    fn refuses_other_modifiers_and_invalid_text() {
        for bad in [
            "d",
            "alt+d",
            "ctrl+shift+d",
            "ctrl+alt+d",
            "ctrl+",
            "anything",
        ] {
            assert!(parse_hotkey(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn a_key_that_sends_no_copy_can_combine_modifiers() {
        for text in ["alt+d", "ctrl+shift+d", "ctrl+alt+h", "f7"] {
            assert!(parse_free_hotkey(text).is_ok(), "{text}");
        }
        for bad in ["alt+f4", "alt+tab", "super+d", "h", "alt+space"] {
            assert!(parse_free_hotkey(bad).is_err(), "{bad} should be refused");
        }
        let both = parse_free_hotkey("ctrl+shift+d").expect("ok");
        assert_eq!(label(&both), "Ctrl + Shift + D");
    }
}
