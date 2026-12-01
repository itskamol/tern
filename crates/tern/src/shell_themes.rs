//! The shell's side of the theme picker: opening the overlay entity, previewing schemes on open
//! tabs, saving or reverting settings, and handing the entity handle to the overlay slot.

use gpui::{Context, Entity, Window};

use super::Shell;
use crate::theme_picker::{ThemePicker, ThemePickerEvent, ThemeTarget};

impl Shell {
    pub(super) fn open_active_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.active_session_tab() else {
            return;
        };
        let host = self.tabs[ix].front().host.clone();
        self.open_theme_picker(ThemeTarget::Host(host), window, cx);
    }

    pub(crate) fn open_theme_picker(
        &mut self,
        target: ThemeTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saved = self.theme_value(&target);
        let theme = self.theme;
        self.mount_overlay(
            crate::main_area::Overlay::Theme,
            window,
            cx,
            |cx| ThemePicker::new(target, saved, theme, cx),
            Self::on_theme_picker_event,
            |shell, mounted| shell.theme_picker = Some(mounted),
        );
    }

    pub(super) fn theme_picker(&self) -> Option<Entity<ThemePicker>> {
        self.theme_picker.as_ref().map(|m| m.entity.clone())
    }

    pub(super) fn retheme_theme_picker(&self, cx: &mut Context<Self>) {
        if let Some(picker) = self.theme_picker() {
            let theme = self.theme;
            picker.update(cx, |p, cx| p.set_theme(theme, cx));
        }
    }

    fn theme_value(&self, target: &ThemeTarget) -> Option<String> {
        match target {
            ThemeTarget::Default => self.settings.terminal_theme.clone(),
            ThemeTarget::Host(alias) => self.settings.host_themes.get(alias).cloned(),
        }
    }

    /// Sets the value in memory and restyles the tabs; `save` also writes settings.json.
    fn set_theme_value(
        &mut self,
        target: &ThemeTarget,
        value: Option<&str>,
        save: bool,
        cx: &mut Context<Self>,
    ) {
        let value = value.map(str::to_owned);
        let apply = |s: &mut crate::settings::Settings| match target {
            ThemeTarget::Default => s.terminal_theme = value.clone(),
            ThemeTarget::Host(alias) => match &value {
                Some(v) => {
                    s.host_themes.insert(alias.clone(), v.clone());
                }
                None => {
                    s.host_themes.remove(alias);
                }
            },
        };
        if save {
            self.update_settings(apply, cx);
        } else {
            // A preview: shown, not saved.
            apply(&mut self.settings);
            self.restyle_tabs(cx);
        }
        cx.notify();
    }

    fn on_theme_picker_event(
        &mut self,
        event: &ThemePickerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ThemePickerEvent::Preview { target, value } => {
                self.set_theme_value(target, value.as_deref(), false, cx);
            }
            ThemePickerEvent::Keep { target, value } => {
                if self.theme_picker.take().is_none() {
                    return;
                }
                self.set_theme_value(target, value.as_deref(), true, cx);
                self.close_overlay(crate::main_area::Overlay::Theme);
                self.apply_focus(window, cx);
            }
            ThemePickerEvent::Revert { target, saved } => {
                if self.theme_picker.take().is_none() {
                    return;
                }
                self.set_theme_value(target, saved.as_deref(), false, cx);
                self.close_overlay(crate::main_area::Overlay::Theme);
                self.apply_focus(window, cx);
            }
        }
    }

    /// Drops the theme picker when replaced by another overlay, reverting any unsaved preview.
    pub(super) fn discard_theme_picker(&mut self, cx: &mut Context<Self>) {
        if let Some(mounted) = self.theme_picker.take() {
            let (target, saved) = mounted.entity.read(cx).revert_state();
            self.set_theme_value(&target, saved.as_deref(), false, cx);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use gpui::{KeyDownEvent, Keystroke, Modifiers, PlatformInput};

    use super::super::testing::TestShell;
    use crate::settings::Settings;
    use crate::theme::themes;
    use crate::theme_picker::ThemeTarget;

    fn key_down(key: &str) -> PlatformInput {
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: key.into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        })
    }

    #[test]
    fn shell_previews_without_saving_reverts_on_escape_and_saves_on_enter() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());
        let first_scheme = themes::all()[0].name.clone();

        shell.update(|s, window, cx| {
            s.open_theme_picker(ThemeTarget::Default, window, cx);
        });
        shell.dispatch_event(key_down("down"));

        // Live preview changed in-memory settings without writing settings.json yet.
        shell.read(|s, _| {
            assert_eq!(
                s.settings.terminal_theme.as_deref(),
                Some(first_scheme.as_str())
            );
            assert!(s.theme_picker().is_some());
        });
        assert_eq!(Settings::load(dir.path()).terminal_theme, None);

        // Escape reverts the preview and closes the overlay.
        shell.dispatch_event(key_down("escape"));
        shell.read(|s, _| {
            assert_eq!(s.settings.terminal_theme, None);
            assert!(s.theme_picker().is_none());
        });

        // Open again, move down, press Enter: persists to settings.json and closes.
        shell.update(|s, window, cx| {
            s.open_theme_picker(ThemeTarget::Default, window, cx);
        });
        shell.dispatch_event(key_down("down"));
        shell.dispatch_event(key_down("enter"));
        shell.read(|s, _| {
            assert_eq!(
                s.settings.terminal_theme.as_deref(),
                Some(first_scheme.as_str())
            );
            assert!(s.theme_picker().is_none());
        });
        assert_eq!(
            Settings::load(dir.path()).terminal_theme.as_deref(),
            Some(first_scheme.as_str())
        );
    }

    #[test]
    fn replacing_theme_picker_with_another_overlay_reverts_unsaved_preview() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = TestShell::open(dir.path());
        let first_scheme = themes::all()[0].name.clone();

        shell.update(|s, window, cx| {
            s.open_theme_picker(ThemeTarget::Default, window, cx);
        });
        shell.dispatch_event(key_down("down"));
        shell.read(|s, _| {
            assert_eq!(
                s.settings.terminal_theme.as_deref(),
                Some(first_scheme.as_str())
            );
        });

        // Opening another overlay discards the theme picker and reverts its preview.
        shell.update(|s, window, cx| {
            s.toggle_picker(window, cx);
        });
        shell.read(|s, _| {
            assert!(s.theme_picker().is_none());
            assert_eq!(s.settings.terminal_theme, None);
        });
    }
}
