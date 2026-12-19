//! Tokigami: the check marks of our own on/off menu items (Jesper Makes fork).
//!
//! Upstream ticks a menu item whenever `menus::state_of` gives it a checked state: the bar turns it
//! into a check item, draws the tick in the theme's colours, says checked or not checked to the
//! accessibility tree, and puts `checked` in `ui.menu.list` and the command states agents read.
//! This file answers that state for our toggles. One hook line in `menus::state_of` asks it; a new
//! toggle gets its tick by adding a row to `tick`.

use crate::hyprcut_look::{self, Look};

/// Hook, `menus::state_of`: the tick of one of our toggles, read from the live setting each pass,
/// so it follows a key press, a restart and an automation call alike. `None`: not ours.
pub fn checked(id: &str) -> Option<bool> {
    if id == crate::hyprcut_record_tab::COMMAND {
        return crate::hyprcut::enabled().then(crate::hyprcut_record_tab::on);
    }
    tick(id, crate::hyprcut::enabled(), hyprcut_look::look())
}

/// The tick of `id` with the skin on or off and the look as given. With the
/// skin off our commands do nothing, so their items carry no tick.
fn tick(id: &str, skin: bool, look: Look) -> Option<bool> {
    if !skin {
        return None;
    }
    match id {
        hyprcut_look::COMMAND => Some(look == Look::Tokigami),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_toggle_is_ticked_only_while_it_is_on() {
        for look in [Look::Tokigami, Look::Omarchy] {
            assert_eq!(tick(hyprcut_look::COMMAND, true, look), Some(look == Look::Tokigami), "the look's tick follows the look");
            assert_eq!(tick(hyprcut_look::COMMAND, false, look), None, "no tick with the skin off");
            assert_eq!(tick("file.open", true, look), None, "other items stay plain");
        }
    }
}
