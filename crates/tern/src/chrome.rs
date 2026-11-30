// Adapted from zeron crates/ui/src/app_menus.rs (MIT).
// Adapted from zeron crates/ui/src/shell.rs (traffic-light-aware titlebar layout) (MIT).
// Adapted from zeron crates/ui/src/shell.rs (WidthTween, sidebar resize handle, DragGhost) (MIT).
//! The window's chrome: the macOS menu bar and its app-wide shortcuts (without `set_menus` macOS
//! shows no menu and ⌘Q does nothing), the custom titlebar (app name, tabs, and an empty strip
//! that drags the window), and the sidebar width animation with the drag that resizes it.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Context, Empty, InteractiveElement, IntoElement, KeyBinding, MouseButton, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, WindowControlArea, actions, div, px,
};
#[cfg(target_os = "macos")]
use gpui::{Menu, MenuItem, OsAction, SystemMenuType};

use crate::hover::{Accessible as _, HoverFade as _};
use crate::settings::{SIDEBAR_MAX, SIDEBAR_MIN};
use crate::theme::{SPACE_SM, TITLEBAR_HEIGHT, TITLEBAR_TOP_PAD, Theme, titlebar_content_start};

actions!(
    tern,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        Minimize,
        Zoom,
        ToggleFullScreen,
        BringAllToFront,
        OpenHelp
    ]
);

const HELP_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "#readme");

/// Quits, unless copies are running: the window asks first.
fn quit(cx: &mut App) {
    let shell = crate::shell::main_window(cx);
    match shell {
        Some(window) => {
            if window
                .update(cx, |shell, window, cx| shell.request_quit(window, cx))
                .is_err()
            {
                cx.quit();
            }
        }
        None => cx.quit(),
    }
}

pub fn init_menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| quit(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| with_active_window(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| with_active_window(cx, |w| w.zoom_window()));
    cx.on_action(|_: &ToggleFullScreen, cx| with_active_window(cx, |w| w.toggle_fullscreen()));
    cx.on_action(|_: &BringAllToFront, cx| cx.activate(true));
    cx.on_action(|_: &OpenHelp, cx| cx.open_url(HELP_URL));
    // Only macOS has an application menu bar; elsewhere the chords below are all there is.
    #[cfg(target_os = "macos")]
    cx.set_menus(app_menus());
}

/// The menus every Mac app has (HIG: Menus), so each shortcut can be found where people look
/// for it. An item whose action nothing in focus handles is shown disabled.
#[cfg(target_os = "macos")]
fn app_menus() -> Vec<Menu> {
    use crate::shell::{
        CheckForUpdates, ClosePane, DecreaseFontSize, EqualizePanes, FocusPaneDown, FocusPaneLeft,
        FocusPaneRight, FocusPaneUp, IncreaseFontSize, NewConnection, OpenFiles, OpenSettings,
        ResetFontSize, ShowAbout, SplitDown, SplitDownWithHost, SplitRight, SplitRightWithHost,
        ToggleFilesPanel, ToggleSidebar, ToggleSnippets, ZoomPane,
    };
    use crate::shell::{RedoHosts, UndoHosts};
    use crate::tabs::{CloseTab, NextTab, PrevTab};
    use crate::text_input::{Copy, Cut, Paste, SelectAll};
    let menu = |name: &str, items| Menu {
        name: name.to_owned().into(),
        items,
        disabled: false,
    };
    vec![
        menu(
            "tern",
            vec![
                MenuItem::action("About tern", ShowAbout),
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::separator(),
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide tern", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit tern", Quit),
            ],
        ),
        menu(
            "File",
            vec![
                MenuItem::action("New Connection…", NewConnection),
                MenuItem::action("New Tab…", crate::picker::ToggleHostPicker),
                MenuItem::separator(),
                MenuItem::action("Close Tab", CloseTab),
            ],
        ),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Undo", UndoHosts, OsAction::Undo),
                MenuItem::os_action("Redo", RedoHosts, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Clear Scrollback", crate::shell::ClearTerminal),
                MenuItem::action("Find Host…", crate::shell::FocusHostSearch),
                MenuItem::action("Command History…", crate::shell::ToggleCommandHistory),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Show or Hide Sidebar", ToggleSidebar),
                MenuItem::action("Files Panel", ToggleFilesPanel),
                MenuItem::action("Files Tab", OpenFiles),
                MenuItem::separator(),
                MenuItem::action("Bigger Text", IncreaseFontSize),
                MenuItem::action("Smaller Text", DecreaseFontSize),
                MenuItem::action("Actual Size", ResetFontSize),
                MenuItem::separator(),
                MenuItem::action("Enter Full Screen", ToggleFullScreen),
            ],
        ),
        menu(
            "Shell",
            vec![
                MenuItem::action("Split Right", SplitRight),
                MenuItem::action("Split Down", SplitDown),
                MenuItem::action("Split Right with Host…", SplitRightWithHost),
                MenuItem::action("Split Down with Host…", SplitDownWithHost),
                MenuItem::separator(),
                MenuItem::action("Focus Pane Left", FocusPaneLeft),
                MenuItem::action("Focus Pane Right", FocusPaneRight),
                MenuItem::action("Focus Pane Up", FocusPaneUp),
                MenuItem::action("Focus Pane Down", FocusPaneDown),
                MenuItem::action("Close Pane", ClosePane),
                MenuItem::action("Equalize Panes", EqualizePanes),
                MenuItem::action("Zoom Pane", ZoomPane),
                MenuItem::separator(),
                MenuItem::action("Snippets…", ToggleSnippets),
                MenuItem::action("Fill Password", crate::shell::FillPassword),
            ],
        ),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Show Next Tab", NextTab),
                MenuItem::action("Show Previous Tab", PrevTab),
                MenuItem::separator(),
                MenuItem::action("Bring All to Front", BringAllToFront),
            ],
        ),
        menu("Help", vec![MenuItem::action("tern Help", OpenHelp)]),
    ]
}

/// The menu's own chords; not rebindable, as in every macOS app. Windows and Linux have only
/// Quit (Ctrl+Shift+Q); there is no Hide, and the window manager minimises.
#[cfg(not(target_os = "macos"))]
pub fn menu_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("ctrl-shift-q", Quit, None)]
}

/// The menu's own chords; not rebindable, as in every macOS app.
#[cfg(target_os = "macos")]
pub fn menu_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
        // A text field has no history of its own yet; ⌘Z there must not undo a host.
        KeyBinding::new("cmd-z", crate::shell::UndoHosts, Some("!TextInput")),
        KeyBinding::new("shift-cmd-z", crate::shell::RedoHosts, Some("!TextInput")),
    ]
}

fn with_active_window(cx: &mut App, f: impl FnOnce(&mut Window)) {
    if let Some(window) = cx.active_window() {
        window.update(cx, |_, window, _| f(window)).ok();
    }
}

/// The titlebar's Activity (ADR 0002): the Activity showing there now, and whether its list
/// is open.
pub struct Activity {
    pub text: Option<gpui::SharedString>,
    pub open: bool,
}

/// zeron's titlebar cluster: the sidebar toggle and + (find a host) at x = 88, 24 pt buttons,
/// 16 pt icons, then the tabs. At the right end, the Activity button in the same 24 pt control.
pub fn render_titlebar(
    t: &Theme,
    fullscreen: bool,
    sidebar_open: bool,
    tabs: impl IntoElement,
    activity: Activity,
    cx: &mut gpui::Context<crate::shell::Shell>,
) -> impl IntoElement {
    div()
        .h(px(TITLEBAR_HEIGHT))
        .flex_none()
        .pt(px(TITLEBAR_TOP_PAD))
        .pl(px(titlebar_content_start(fullscreen)))
        .pr(px(SPACE_SM))
        .flex()
        .items_center()
        .gap(px(SPACE_SM))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(
                    control("toggle-sidebar", t)
                        .icon_button("Toggle sidebar", t)
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_sidebar(cx)))
                        .child(crate::icons::sidebar_glyph(sidebar_open, 16., t.muted)),
                )
                .child(
                    control("find-host", t)
                        .icon_button("New tab: find a host", t)
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_picker(w, cx)))
                        .child(
                            crate::icons::icon(crate::icons::PLUS)
                                .size(px(16.))
                                .text_color(t.muted),
                        ),
                ),
        )
        .child(tabs)
        .child(
            div()
                // The drag strip keeps a grab area even when the tabs fill the bar.
                .flex_1()
                .min_w(px(48.))
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()),
        )
        .when_some(activity.text, |el, text| {
            // The status line's 11 pt, and never wider than the sidebar's default, so the tabs
            // keep their room at the 900 pt minimum.
            el.child(
                div()
                    .min_w_0()
                    .max_w(px(crate::settings::SIDEBAR_DEFAULT))
                    .truncate()
                    .text_size(px(crate::statusline::TEXT_SIZE))
                    .text_color(t.muted)
                    .child(text),
            )
        })
        .child(
            control("activity", t)
                .icon_button("Activity", t)
                // Held at the control's own hover tint while its list is open.
                .when(activity.open, |el| el.bg(t.ink(0.11)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, e: &gpui::MouseDownEvent, _, _| s.activity_button_down(e)),
                )
                .on_click(cx.listener(|s, _, _, cx| s.toggle_activity_list(cx)))
                .child(
                    crate::icons::icon(crate::icons::INFO)
                        .size(px(16.))
                        .text_color(t.muted),
                ),
        )
}

pub(crate) fn control(id: &'static str, t: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover_fade(
            format!("titlebar-{id}"),
            gpui::transparent_black(),
            t.ink(0.11),
        )
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// zeron's pane transition: 200 ms ease-out.
pub const TWEEN: Duration = Duration::from_millis(200);
/// Half the width of the invisible grab strip centred on the sidebar edge.
pub const HANDLE_HALF_WIDTH: f32 = 10.0;

#[derive(Debug, Clone, Copy)]
pub struct WidthTween {
    pub from: f32,
    pub to: f32,
    pub started: Instant,
}

impl WidthTween {
    pub fn new(from: f32, to: f32) -> Self {
        Self {
            from,
            to,
            started: Instant::now(),
        }
    }

    /// The width now, or `None` once the tween has finished.
    pub fn sample(&self, now: Instant) -> Option<f32> {
        let elapsed = now.saturating_duration_since(self.started);
        (elapsed < TWEEN).then(|| width_at(self.from, self.to, elapsed))
    }
}

/// Ease-out cubic from `from` to `to` over [`TWEEN`].
pub fn width_at(from: f32, to: f32, elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / TWEEN.as_secs_f32()).clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - t).powi(3);
    from + (to - from) * eased
}

/// Sidebar width for a pointer at window x `x`: the sidebar starts at the window's left edge.
pub fn dragged_width(x: f32) -> f32 {
    x.clamp(SIDEBAR_MIN, SIDEBAR_MAX)
}

/// Drag payload for the sidebar handle.
pub struct SidebarResize;

/// gpui needs a view to show under the pointer while dragging; the resize shows nothing.
pub struct DragGhost;

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tween_starts_at_from_ends_at_to_and_is_front_loaded() {
        assert_eq!(width_at(256.0, 0.0, Duration::ZERO), 256.0);
        assert_eq!(width_at(256.0, 0.0, TWEEN), 0.0);
        // Ease-out covers more than half the distance in the first half of the time.
        let half = width_at(0.0, 100.0, TWEEN / 2);
        assert!(half > 50.0 && half < 100.0, "{half}");
    }

    #[test]
    fn finished_tween_samples_none() {
        let tween = WidthTween::new(0.0, 256.0);
        assert!(tween.sample(tween.started).is_some());
        assert!(tween.sample(tween.started + TWEEN).is_none());
    }

    /// The macOS app menu as it was before the command table built it: every item with its
    /// action, OS role and the chord the installed bindings give it.
    #[cfg(target_os = "macos")]
    const MENU_BEFORE_TABLE: &[(&str, &[&str])] = &[
        (
            "tern",
            &[
                "About tern | tern::ShowAbout |  | -",
                "Check for Updates… | tern::CheckForUpdates |  | -",
                "-",
                "Settings… | tern::OpenSettings | cmd-, | -",
                "-",
                "Services",
                "-",
                "Hide tern | tern::Hide | cmd-h | -",
                "Hide Others | tern::HideOthers | alt-cmd-h | -",
                "Show All | tern::ShowAll |  | -",
                "-",
                "Quit tern | tern::Quit | cmd-q | -",
            ],
        ),
        (
            "File",
            &[
                "New Connection… | tern::NewConnection | cmd-n | -",
                "New Tab… | tern::ToggleHostPicker | cmd-t | -",
                "-",
                "Close Tab | tern::CloseTab | cmd-w | -",
            ],
        ),
        (
            "Edit",
            &[
                "Undo | tern::UndoHosts | cmd-z | undo",
                "Redo | tern::RedoHosts | cmd-shift-z | redo",
                "-",
                "Cut | text_input::Cut | cmd-x | cut",
                "Copy | text_input::Copy | cmd-c | copy",
                "Paste | text_input::Paste | cmd-v | paste",
                "Select All | text_input::SelectAll | cmd-a | select-all",
                "-",
                "Clear Scrollback | tern::ClearTerminal | cmd-k | -",
                "Find Host… | tern::FocusHostSearch | cmd-shift-f | -",
                "Command History… | tern::ToggleCommandHistory | cmd-r | -",
            ],
        ),
        (
            "View",
            &[
                "Show or Hide Sidebar | tern::ToggleSidebar | cmd-b | -",
                "Files Panel | tern::ToggleFilesPanel | cmd-shift-o | -",
                "Files Tab | tern::OpenFiles | alt-cmd-o | -",
                "-",
                "Bigger Text | tern::IncreaseFontSize | cmd-= | -",
                "Smaller Text | tern::DecreaseFontSize | cmd-- | -",
                "Actual Size | tern::ResetFontSize | cmd-0 | -",
                "-",
                "Enter Full Screen | tern::ToggleFullScreen | ctrl-cmd-f | -",
            ],
        ),
        (
            "Shell",
            &[
                "Split Right | tern::SplitRight | cmd-d | -",
                "Split Down | tern::SplitDown | cmd-shift-d | -",
                "Split Right with Host… | tern::SplitRightWithHost | alt-cmd-d | -",
                "Split Down with Host… | tern::SplitDownWithHost |  | -",
                "-",
                "Focus Pane Left | tern::FocusPaneLeft | alt-cmd-left | -",
                "Focus Pane Right | tern::FocusPaneRight | alt-cmd-right | -",
                "Focus Pane Up | tern::FocusPaneUp | alt-cmd-up | -",
                "Focus Pane Down | tern::FocusPaneDown | alt-cmd-down | -",
                "Close Pane | tern::ClosePane |  | -",
                "Equalize Panes | tern::EqualizePanes |  | -",
                "Zoom Pane | tern::ZoomPane | cmd-shift-enter | -",
                "-",
                "Snippets… | tern::ToggleSnippets | cmd-shift-s | -",
                "Fill Password | tern::FillPassword | cmd-\\ | -",
            ],
        ),
        (
            "Window",
            &[
                "Minimize | tern::Minimize | cmd-m | -",
                "Zoom | tern::Zoom |  | -",
                "-",
                "Show Next Tab | tern::NextTab | cmd-shift-] | -",
                "Show Previous Tab | tern::PrevTab | cmd-shift-[ | -",
                "-",
                "Bring All to Front | tern::BringAllToFront |  | -",
            ],
        ),
        ("Help", &["tern Help | tern::OpenHelp |  | -"]),
    ];

    #[cfg(target_os = "macos")]
    fn first_chord(action: &str) -> String {
        let installed = menu_bindings()
            .into_iter()
            .chain(crate::keymap::Keymap::default().bindings())
            .chain(crate::text_input::bindings());
        for binding in installed {
            if binding.action().name() == action {
                return binding.keystrokes()[0].unparse();
            }
        }
        String::new()
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_app_menu_is_what_it_was_before_the_command_table() {
        let os = |role: Option<OsAction>| match role {
            None => "-",
            Some(OsAction::Cut) => "cut",
            Some(OsAction::Copy) => "copy",
            Some(OsAction::Paste) => "paste",
            Some(OsAction::SelectAll) => "select-all",
            Some(OsAction::Undo) => "undo",
            Some(OsAction::Redo) => "redo",
        };
        let actual: Vec<(String, Vec<String>)> = app_menus()
            .into_iter()
            .map(|menu| {
                let items = menu
                    .items
                    .into_iter()
                    .map(|item| match item {
                        MenuItem::Separator => "-".to_owned(),
                        MenuItem::SystemMenu(os_menu) => os_menu.name.to_string(),
                        MenuItem::Action {
                            name,
                            action,
                            os_action,
                            ..
                        } => format!(
                            "{name} | {} | {} | {}",
                            action.name(),
                            first_chord(action.name()),
                            os(os_action)
                        ),
                        MenuItem::Submenu(_) => "submenu".to_owned(),
                    })
                    .collect();
                (menu.name.to_string(), items)
            })
            .collect();
        let expected: Vec<(String, Vec<String>)> = MENU_BEFORE_TABLE
            .iter()
            .map(|(name, items)| {
                (
                    (*name).to_owned(),
                    items.iter().map(|i| (*i).to_owned()).collect(),
                )
            })
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn drag_is_clamped_to_the_sidebar_range() {
        assert_eq!(dragged_width(50.0), SIDEBAR_MIN);
        assert_eq!(dragged_width(300.0), 300.0);
        assert_eq!(dragged_width(1200.0), SIDEBAR_MAX);
    }
}
