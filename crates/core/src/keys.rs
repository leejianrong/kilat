// Copyright 2026 Kilat contributors
// SPDX-License-Identifier: Apache-2.0

//! X11 keysyms for characters and for key combos written the way a model would ("ctrl+l", "Enter").

const MODIFIERS: [(&str, i32); 7] = [
    ("ctrl", 0xffe3),
    ("shift", 0xffe1),
    ("alt", 0xffe9),
    ("super", 0xffeb),
    ("win", 0xffeb),
    ("cmd", 0xffeb),
    ("meta", 0xffeb),
];
const NAMED: [(&str, i32); 16] = [
    ("enter", 0xff0d),
    ("return", 0xff0d),
    ("tab", 0xff09),
    ("escape", 0xff1b),
    ("esc", 0xff1b),
    ("backspace", 0xff08),
    ("delete", 0xffff),
    ("space", 0x20),
    ("up", 0xff52),
    ("down", 0xff54),
    ("left", 0xff51),
    ("right", 0xff53),
    ("home", 0xff50),
    ("end", 0xff57),
    ("pageup", 0xff55),
    ("pagedown", 0xff56),
];

/// Keysym for a character: Latin-1 maps directly, others use the Unicode range.
pub fn keysym_for(c: char) -> i32 {
    match c {
        '\n' => 0xff0d,
        '\t' => 0xff09,
        c if (c as u32) < 0x100 => c as i32,
        c => (0x0100_0000 | c as u32) as i32,
    }
}

/// Parses "ctrl+shift+t" or "Enter" into keysyms in press order: modifiers first, the key last.
pub fn parse_combo(combo: &str) -> Option<Vec<i32>> {
    let lower = combo.to_lowercase();
    let (key, mods) = lower
        .split('+')
        .map(str::trim)
        .collect::<Vec<_>>()
        .split_last()
        .map(|(k, m)| (k.to_string(), m.to_vec()))?;
    let mut keys = mods
        .iter()
        .map(|m| MODIFIERS.iter().find(|(n, _)| n == m).map(|(_, k)| *k))
        .collect::<Option<Vec<_>>>()?;
    // a bare "super" opens the launcher, so a modifier name is also a valid last key
    let last = if let Some((_, k)) = NAMED
        .iter()
        .chain(MODIFIERS.iter())
        .find(|(n, _)| *n == key)
    {
        *k
    } else if let Some(n) = key
        .strip_prefix('f')
        .and_then(|n| n.parse::<i32>().ok())
        .filter(|n| (1..=12).contains(n))
    {
        0xffbd + n
    } else {
        let mut chars = key.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => keysym_for(c),
            _ => return None,
        }
    };
    keys.push(last);
    Some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_super_is_a_key() {
        assert_eq!(parse_combo("super"), Some(vec![0xffeb]));
        assert_eq!(parse_combo("Win+d"), Some(vec![0xffeb, 0x64]));
    }

    #[test]
    fn characters() {
        assert_eq!(keysym_for('a'), 0x61);
        assert_eq!(keysym_for('\n'), 0xff0d);
        assert_eq!(keysym_for('é'), 0xe9);
        assert_eq!(keysym_for('€'), 0x0100_20ac);
    }

    #[test]
    fn combos() {
        assert_eq!(parse_combo("Enter"), Some(vec![0xff0d]));
        assert_eq!(parse_combo("ctrl+l"), Some(vec![0xffe3, 0x6c]));
        assert_eq!(
            parse_combo("Ctrl + Shift + T"),
            Some(vec![0xffe3, 0xffe1, 0x74])
        );
        assert_eq!(parse_combo("F5"), Some(vec![0xffc2]));
    }

    #[test]
    fn rejects_bad_combos() {
        for bad in ["", "ctrl+", "bogus+a", "ctrl+enterr", "f13", "ab"] {
            assert_eq!(parse_combo(bad), None, "{bad}");
        }
    }
}
