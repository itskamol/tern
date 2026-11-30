//! Main area navigation, single-overlay coordination, tab rename identity, and keyboard focus
//! rules. Pure state with no GPUI dependency; `Shell` applies the resulting [`FocusTarget`]
//! through one adapter.

use crate::tab_set::TabId;

/// What fills the window body beside the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route<S: Copy + Eq> {
    ActiveTab,
    Settings(S),
}

/// Every transient layer that can sit above the main area; at most one is open at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Picker,
    ConnectionForm,
    Import,
    SnippetPicker,
    SnippetForm,
    History,
    Theme,
    Broadcast,
    ContextMenu,
    QuitAsk,
}

/// Outcome of asking [`MainArea::open_overlay`] to show an overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOverlay {
    /// The overlay is now active; if another overlay was open, the caller must drop its state.
    Opened { replaced: Option<Overlay> },
    /// A blocking overlay (such as [`Overlay::QuitAsk`]) is open and refuses replacement.
    Refused,
}

/// Where keyboard focus belongs after a route, overlay, or tab transition.
///
/// Priority: **overlay -> Settings -> focused pane -> window root**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Overlay(Overlay),
    Settings,
    FocusedPane,
    Root,
}

/// Window-level route, overlay slot, and active tab rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainArea<S: Copy + Eq> {
    route: Route<S>,
    overlay: Option<Overlay>,
    renaming: Option<TabId>,
}

impl<S: Copy + Eq> Default for MainArea<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: Copy + Eq> MainArea<S> {
    pub fn new() -> Self {
        Self {
            route: Route::ActiveTab,
            overlay: None,
            renaming: None,
        }
    }

    pub fn settings_section(&self) -> Option<S> {
        match self.route {
            Route::ActiveTab => None,
            Route::Settings(section) => Some(section),
        }
    }

    pub fn in_settings(&self) -> bool {
        matches!(self.route, Route::Settings(_))
    }

    pub fn overlay(&self) -> Option<Overlay> {
        self.overlay
    }

    pub fn has_overlay(&self) -> bool {
        self.overlay().is_some()
    }

    pub fn is_overlay_open(&self, which: Overlay) -> bool {
        self.overlay() == Some(which)
    }

    pub fn renaming(&self) -> Option<TabId> {
        self.renaming
    }

    /// Moves to `route`.
    pub fn go(&mut self, route: Route<S>) {
        self.route = route;
    }

    /// Opens `next` in the single overlay slot.
    ///
    /// Default policy is replace: any existing overlay is returned in `replaced` so its owner can
    /// drop its state. [`Overlay::QuitAsk`] refuses replacement by any other overlay.
    pub fn open_overlay(&mut self, next: Overlay) -> OpenOverlay {
        if self.overlay == Some(Overlay::QuitAsk) && next != Overlay::QuitAsk {
            return OpenOverlay::Refused;
        }
        let replaced = self.overlay.replace(next);
        OpenOverlay::Opened { replaced }
    }

    /// Closes `which` if it is the open overlay.
    pub fn close_overlay(&mut self, which: Overlay) -> bool {
        if self.overlay == Some(which) {
            self.overlay = None;
            true
        } else {
            false
        }
    }

    /// Dismisses any non-blocking overlay before a route/focus navigation.
    ///
    /// Returns `Err(())` when a blocking overlay ([`Overlay::QuitAsk`]) is open and refuses
    /// navigation, `Ok(Some(prev))` when an overlay was dismissed, or `Ok(None)` when none was.
    pub fn dismiss_overlay_for_navigation(&mut self) -> Result<Option<Overlay>, ()> {
        if self.overlay == Some(Overlay::QuitAsk) {
            return Err(());
        }
        Ok(self.overlay.take())
    }

    pub fn start_rename(&mut self, id: TabId) {
        self.renaming = Some(id);
    }

    pub fn finish_rename(&mut self) -> Option<TabId> {
        self.renaming.take()
    }

    /// Clears `renaming` if `id` was the tab being renamed; returns `true` when it was cleared.
    pub fn tab_closed(&mut self, id: TabId) -> bool {
        if self.renaming == Some(id) {
            self.renaming = None;
            true
        } else {
            false
        }
    }

    /// Where keyboard focus belongs right now.
    pub fn focus_target(&self, has_active_tab: bool) -> FocusTarget {
        if let Some(overlay) = self.overlay {
            return FocusTarget::Overlay(overlay);
        }
        if self.in_settings() {
            return FocusTarget::Settings;
        }
        if has_active_tab {
            return FocusTarget::FocusedPane;
        }
        FocusTarget::Root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Section {
        Appearance,
        Connections,
    }

    #[test]
    fn closing_form_inside_settings_focuses_settings_not_hidden_terminal() {
        let mut area = MainArea::<Section>::new();
        area.go(Route::Settings(Section::Connections));
        assert_eq!(
            area.open_overlay(Overlay::ConnectionForm),
            OpenOverlay::Opened { replaced: None }
        );
        assert_eq!(
            area.focus_target(true),
            FocusTarget::Overlay(Overlay::ConnectionForm)
        );
        assert!(area.close_overlay(Overlay::ConnectionForm));
        assert_eq!(area.focus_target(true), FocusTarget::Settings);
    }

    #[test]
    fn closing_other_tabs_clears_rename_of_closed_tab_and_keeps_kept_tab() {
        let mut area = MainArea::<Section>::new();
        area.start_rename(2);
        // Closing tab 1 leaves tab 2's rename intact.
        assert!(!area.tab_closed(1));
        assert_eq!(area.renaming(), Some(2));
        // "Close others" keeping tab 3 closes tabs 1 and 2 -> rename clears.
        let cleared = [1, 2].into_iter().any(|id| area.tab_closed(id));
        assert!(cleared);
        assert_eq!(area.renaming(), None);
    }

    #[test]
    fn opening_second_overlay_replaces_first_except_quit_ask_refuses() {
        let mut area = MainArea::<Section>::new();
        assert_eq!(
            area.open_overlay(Overlay::Picker),
            OpenOverlay::Opened { replaced: None }
        );
        assert_eq!(
            area.open_overlay(Overlay::SnippetPicker),
            OpenOverlay::Opened {
                replaced: Some(Overlay::Picker)
            }
        );
        assert_eq!(area.overlay(), Some(Overlay::SnippetPicker));

        // QuitAsk replaces an open picker, and then refuses any other overlay.
        assert_eq!(
            area.open_overlay(Overlay::QuitAsk),
            OpenOverlay::Opened {
                replaced: Some(Overlay::SnippetPicker)
            }
        );
        assert_eq!(area.open_overlay(Overlay::Picker), OpenOverlay::Refused);
        assert_eq!(area.overlay(), Some(Overlay::QuitAsk));
        assert_eq!(area.dismiss_overlay_for_navigation(), Err(()));

        // Closing QuitAsk lets overlays open again.
        assert!(area.close_overlay(Overlay::QuitAsk));
        assert_eq!(
            area.open_overlay(Overlay::Picker),
            OpenOverlay::Opened { replaced: None }
        );
    }

    #[test]
    fn switching_between_settings_and_active_tab_updates_route() {
        let mut area = MainArea::<Section>::new();
        area.go(Route::Settings(Section::Appearance));
        assert!(area.in_settings());
        assert_eq!(area.settings_section(), Some(Section::Appearance));

        area.go(Route::ActiveTab);
        assert!(!area.in_settings());
        assert_eq!(area.settings_section(), None);

        area.go(Route::Settings(Section::Connections));
        assert_eq!(area.settings_section(), Some(Section::Connections));
    }

    #[test]
    fn overlay_slot_reports_whether_any_or_a_specific_overlay_is_open() {
        let mut area = MainArea::<Section>::new();
        assert!(!area.has_overlay());
        assert!(!area.is_overlay_open(Overlay::Picker));

        area.open_overlay(Overlay::Picker);
        assert!(area.has_overlay());
        assert!(area.is_overlay_open(Overlay::Picker));
        assert!(!area.is_overlay_open(Overlay::ContextMenu));

        area.open_overlay(Overlay::ContextMenu);
        assert!(area.has_overlay());
        assert!(!area.is_overlay_open(Overlay::Picker));
        assert!(area.is_overlay_open(Overlay::ContextMenu));

        assert!(area.close_overlay(Overlay::ContextMenu));
        assert!(!area.has_overlay());
        assert!(!area.is_overlay_open(Overlay::ContextMenu));
    }

    #[test]
    fn focus_target_falls_back_to_root_without_active_tab_overlay_or_settings() {
        let area = MainArea::<Section>::new();
        assert_eq!(area.focus_target(false), FocusTarget::Root);
        assert_eq!(area.focus_target(true), FocusTarget::FocusedPane);
    }
}
