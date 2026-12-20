//! Tokigami: keys for our window settings (Jesper Makes fork).
//!
//! Upstream binds a key only to commands that land in the journal, so a setting that lives in the
//! open window and changes no film (`hyprcut.look`, `hyprcut.busySeal`) never got
//! the key its registry entry names. One hook line in `shortcuts::bindable` asks [`window_key`]:
//! our own commands that name a default key get it. Upstream's other non-journal commands stay as
//! they were.

use crate::commands::CommandSpec;

/// Hook, `shortcuts::bindable`: true for one of our commands that names its own default key, or has
/// a panel key of ours (`hyprcut_script::PANEL_KEYS`).
pub(crate) fn window_key(c: &CommandSpec) -> bool {
    c.id.starts_with("hyprcut.") && (c.shortcut.is_some() || crate::hyprcut_script::PANEL_KEYS.iter().any(|k| k.0 == c.id))
}

#[cfg(test)]
mod tests {
    use crate::shortcuts::Shortcuts;

    #[test]
    fn our_window_settings_get_their_keys_and_upstream_non_journal_commands_do_not() {
        let s = Shortcuts::default();
        for id in [
            crate::hyprcut_look::LOOK,
            crate::hyprcut_busy::BUSY_SEAL,
            crate::hyprcut_note::OPEN,
            crate::hyprcut_agents::TOGGLE,
            crate::hyprcut_agents::STOP,
            crate::hyprcut_note_keys::NEXT,
            crate::hyprcut_note_keys::PREVIOUS,
            crate::hyprcut_note_keys::TO_AGENT,
        ] {
            let spec = crate::commands::find(id).expect("registered");
            assert!(!spec.journal, "the premise: {id} is a window setting, not a film edit");
            let key = s.primary(id).unwrap_or_else(|| panic!("{id} has no key"));
            let others: Vec<_> =
                s.commands().into_iter().filter(|c| c.id != id && s.primary(c.id.as_ref()).as_deref() == Some(key.as_str())).map(|c| c.id).collect();
            assert!(others.is_empty(), "{id}'s key {key} is also on {others:?}");
        }
        let upstream = crate::commands::command_specs().iter().filter(|c| !c.journal && !c.id.starts_with("hyprcut.") && c.shortcut.is_some());
        for c in upstream {
            assert!(s.command(c.id).is_none(), "{} is upstream's and not in the journal: no key", c.id);
        }
    }
}
