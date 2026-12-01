// Adapted from zeron crates/ui/src/shell/command_palette.rs (palette card, overlay) (MIT).
//! The command history window (⌘R): the commands run on the focused pane's host, newest first,
//! fuzzy-searched with the host picker's matcher. ↵ puts the line at the prompt, ⌘↵ also runs
//! it, ⌫ deletes it from the history, ⌘A switches between this host and all hosts, Esc closes.
//!
//! The query is the shared text field, so text arrives through the platform's input handler (IME
//! and dead keys included). ⌫ deletes the highlighted line, so the query is edited with ⌥⌫ (the
//! field's own: one word) and ⌃U (all of it). The matches are found when the query, the scope or
//! the history changes, never while drawing.

use crate::theme::surface::{Fill, Ground};

use crate::theme::surface::{Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext as _, BorrowAppContext as _, Context, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, anchored,
    deferred, div, point, px,
};

use crate::command_history::{CommandHistory, Entry, Scope};
use crate::hover::HoverFade as _;
use crate::picker;
use crate::text_input::{SelectAll, TextInput};
use crate::theme::Theme;

/// Rows drawn; the search still covers everything, so a query reaches older lines.
const ROWS: usize = 200;

/// What the command history window asks its host (`Shell`) to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryWindowEvent {
    Put { line: String, run: bool },
    Close,
    DeleteFailed,
}

/// The command history overlay entity: owns its query, scope, matches, scroll state, drawing and
/// key handling.
pub struct CommandHistoryWindow {
    /// The focused pane's host.
    alias: String,
    all: bool,
    /// The search field: text reaches it through the platform's input handler, so IME and dead
    /// keys work and synthetic input is typed as it is everywhere else.
    input: Entity<TextInput>,
    /// What the field held when the matches were last found.
    query: String,
    active: usize,
    /// What the query finds, newest first or best first.
    entries: Vec<Entry>,
    scroll: ScrollHandle,
    theme: Theme,
    _watch: Subscription,
}

impl EventEmitter<HistoryWindowEvent> for CommandHistoryWindow {}

impl Focusable for CommandHistoryWindow {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl CommandHistoryWindow {
    pub fn new(alias: String, theme: Theme, cx: &mut Context<Self>) -> Self {
        let colors = theme.input_colors();
        let input = cx.new(|cx| {
            TextInput::new("Search command history…", false, colors, cx).backspace_to_parent()
        });
        let watch = watch_query(
            &input,
            |this: &mut Self, text, cx| {
                this.query = text.to_owned();
                this.active = 0;
                this.search(cx);
            },
            cx,
        );
        let mut window = Self {
            alias,
            all: false,
            input,
            query: String::new(),
            active: 0,
            entries: Vec::new(),
            scroll: ScrollHandle::new(),
            theme,
            _watch: watch,
        };
        window.search(cx);
        window
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Finds the entries again for the query and scope the window has.
    fn search(&mut self, cx: &mut Context<Self>) {
        self.entries = if cx.has_global::<CommandHistory>() {
            let scope = if self.all {
                Scope::All
            } else {
                Scope::Host(&self.alias)
            };
            cx.global::<CommandHistory>().search(scope, &self.query)
        } else {
            Vec::new()
        };
        self.active = self.active.min(self.entries.len().saturating_sub(1));
    }

    /// The highlighted row, kept inside what is drawn.
    fn active_row(&self) -> usize {
        self.active
            .min(self.entries.len().min(ROWS).saturating_sub(1))
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = classify(event);
        if key == Key::Ignore {
            return;
        }
        cx.stop_propagation();
        let shown = self.entries.len().min(ROWS);
        let active = self.active_row();
        match key {
            Key::Move(delta) => {
                if shown > 0 {
                    self.active = crate::tabs::step(self.active, shown, delta);
                    self.scroll.scroll_to_item(self.active);
                }
            }
            // The field reports the change, and the matches are found then.
            Key::Delete => return self.delete_line(cx),
            Key::ClearQuery => self.input.update(cx, |input, cx| input.set_text("", cx)),
            Key::ToggleAll => return self.toggle_scope(cx),
            Key::Put { run } => return self.put_line(active, run, cx),
            Key::Close => return cx.emit(HistoryWindowEvent::Close),
            Key::Ignore => {}
        }
        cx.notify();
    }

    fn toggle_scope(&mut self, cx: &mut Context<Self>) {
        self.all = !self.all;
        self.active = 0;
        self.search(cx);
        cx.notify();
    }

    fn put_line(&mut self, ix: usize, run: bool, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.get(ix) {
            cx.emit(HistoryWindowEvent::Put {
                line: entry.line.clone(),
                run,
            });
        } else {
            cx.emit(HistoryWindowEvent::Close);
        }
    }

    fn delete_line(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get(self.active).cloned() else {
            return;
        };
        if !cx.has_global::<CommandHistory>() {
            return;
        }
        let result =
            cx.update_global(|h: &mut CommandHistory, _| h.delete(&entry.host, &entry.line));
        if let Err(e) = result {
            tracing::warn!(error = %e, "command_history_delete_failed");
            cx.emit(HistoryWindowEvent::DeleteFailed);
        }
        self.search(cx);
        cx.notify();
    }
}

impl Render for CommandHistoryWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let viewport = window.viewport_size();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let active = self.active_row();
        let rows = self.entries.iter().take(ROWS).enumerate().map(|(row, e)| {
            div()
                .id(("history-row", row))
                .mx(px(4.))
                .px(px(12.))
                .py(px(4.))
                .min_h(px(30.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .hover_fade(
                    format!("history-{row}"),
                    gpui::transparent_black(),
                    t.row_active,
                )
                .when(row == active, |el| el.bg(t.row_active))
                .on_click(cx.listener(move |this, _, _, cx| this.put_line(row, false, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(crate::theme::MONO_FONT)
                        .text_size(px(12.5))
                        .child(SharedString::from(e.line.clone())),
                )
                .when(self.all, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(t.text_on(
                                Text::Muted,
                                Surface::on(
                                    Ground::Popup,
                                    if row == active {
                                        Fill::Active
                                    } else {
                                        Fill::None
                                    },
                                ),
                            ))
                            .child(SharedString::from(e.host.clone())),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .w(px(32.))
                        .flex()
                        .justify_end()
                        .text_xs()
                        .text_color(t.text_on(
                            Text::Secondary,
                            Surface::on(
                                Ground::Popup,
                                if row == active {
                                    Fill::Active
                                } else {
                                    Fill::None
                                },
                            ),
                        ))
                        .child(SharedString::from(ago(now, e.at))),
                )
        });
        let scope = if self.all {
            "All hosts".to_owned()
        } else {
            self.alias.clone()
        };
        let combo = cx
            .try_global::<crate::keymap::Keymap>()
            .map(|k| {
                k.combo(crate::keymap::ShortcutId::CommandHistory)
                    .to_owned()
            })
            .unwrap_or_else(|| {
                crate::keymap::Keymap::default()
                    .combo(crate::keymap::ShortcutId::CommandHistory)
                    .to_owned()
            });
        let card = div()
            .id("command-history")
            .w(px(640.0_f32.min(f32::from(viewport.width) - 32.0)))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .on_key_down(cx.listener(Self::on_key_down))
            // The field would take select all first; the window is above it, so it takes it in the
            // capture phase.
            .capture_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.toggle_scope(cx);
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(HistoryWindowEvent::Close)))
            .child(
                div()
                    .min_h(px(44.))
                    .px(px(16.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(t.hairline)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .child(self.input.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(160.))
                            .truncate()
                            .text_xs()
                            .text_color(t.text_on(Text::Muted, Surface::POPUP))
                            .child(SharedString::from(scope)),
                    )
                    .child(picker::kbd(
                        SharedString::from(crate::keymap::badge(&combo)),
                        t,
                    )),
            )
            .child(
                div()
                    .id("history-results")
                    .py(px(8.))
                    .max_h(px(picker::results_height(viewport)))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows)
                    .when(self.entries.is_empty(), |el| {
                        let line = match (self.query.trim().is_empty(), self.all) {
                            (true, false) => format!("No commands yet on {}.", self.alias),
                            (true, true) => "No commands yet.".to_owned(),
                            (false, _) => "No commands match.".to_owned(),
                        };
                        el.child(
                            div()
                                .py(px(24.))
                                .flex()
                                .justify_center()
                                .text_sm()
                                .text_color(t.text_on(Text::Muted, Surface::POPUP))
                                .child(SharedString::from(line)),
                        )
                    }),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(t.hairline)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(px(12.))
                    .gap_y(px(4.))
                    .child(picker::hint("↑ ↓", "Navigate", t))
                    .child(picker::hint("↵", "Put at prompt", t))
                    .child(picker::hint("⌘↵", "Run", t))
                    .child(picker::hint("⌫", "Delete", t))
                    .child(picker::hint(
                        "⌘A",
                        if self.all { "This host" } else { "All hosts" },
                        t,
                    ))
                    .child(picker::hint("Esc", "Close", t)),
            );
        overlay(card.into_any_element(), viewport, t)
    }
}

/// Calls `changed` with the field's text each time it differs from the last text seen, and
/// repaints the host either way.
fn watch_query<T: 'static>(
    input: &Entity<TextInput>,
    changed: impl Fn(&mut T, &str, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Subscription {
    let mut last = String::new();
    cx.observe(input, move |this, input, cx| {
        let text = input.read(cx).text().to_owned();
        if text != last {
            changed(this, &text, cx);
            last = text;
        }
        cx.notify();
    })
}

/// What a keystroke does in the open window.
#[derive(Debug, PartialEq, Eq)]
enum Key {
    Move(isize),
    Put { run: bool },
    Delete,
    ToggleAll,
    Close,
    ClearQuery,
    Ignore,
}

/// The window's own keys. The field hands ⌫ up (`backspace_to_parent`), so it arrives here.
fn classify(event: &KeyDownEvent) -> Key {
    let ks = &event.keystroke;
    let mods = &ks.modifiers;
    match ks.key.as_str() {
        "up" => Key::Move(-1),
        "down" => Key::Move(1),
        "p" if mods.control => Key::Move(-1),
        "n" if mods.control => Key::Move(1),
        "u" if mods.control => Key::ClearQuery,
        "a" if mods.platform => Key::ToggleAll,
        "enter" => Key::Put { run: mods.platform },
        "escape" => Key::Close,
        // A held key would delete a screenful of lines.
        "backspace" if event.is_held => Key::Ignore,
        "backspace" => Key::Delete,
        // Anything else is the field's: text comes through its input handler, not from here.
        _ => Key::Ignore,
    }
}

/// How long ago `at` was, as the row shows it: `now`, `5m`, `3h`, `2d`, `6w`.
fn ago(now: u64, at: u64) -> String {
    let secs = now.saturating_sub(at);
    match secs {
        0..=59 => "now".into(),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h", secs / 3600),
        86_400..=1_209_599 => format!("{}d", secs / 86_400),
        _ => format!("{}w", secs / 604_800),
    }
}

fn overlay(card: AnyElement, viewport: gpui::Size<gpui::Pixels>, t: &Theme) -> AnyElement {
    deferred(
        anchored().position(point(px(0.), px(0.))).child(
            div()
                .occlude()
                .w(viewport.width)
                .h(viewport.height)
                .bg(t.scrim(0.35))
                .flex()
                .items_center()
                .justify_center()
                .child(card),
        ),
    )
    .priority(2)
    .into_any_element()
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        AnyWindowHandle, Focusable as _, KeyDownEvent, Keystroke, Modifiers, TestAppContext,
        VisualTestContext, WindowHandle,
    };

    use super::{CommandHistoryWindow, HistoryWindowEvent, Key, ago, classify};
    use crate::command_history::{CommandHistory, Scope};
    use crate::theme::Theme;

    fn open_window(
        cx: &mut TestAppContext,
        alias: &str,
        seed: &[(&str, &str, u64)],
    ) -> (
        WindowHandle<CommandHistoryWindow>,
        VisualTestContext,
        Rc<RefCell<Vec<HistoryWindowEvent>>>,
        tempfile::TempDir,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut history = CommandHistory::new(dir.path().join("history"));
        for (host, line, at) in seed {
            history.record(host, line, *at).unwrap();
        }
        cx.update(|cx| {
            cx.bind_keys(crate::text_input::bindings());
            cx.set_global(history);
        });
        let events: Rc<RefCell<Vec<HistoryWindowEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let alias = alias.to_owned();
        let handle = cx.add_window(|window, cx| {
            let entity = cx.entity();
            cx.subscribe(&entity, move |_, _, event: &HistoryWindowEvent, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
            let view = CommandHistoryWindow::new(alias, Theme::zeron_dark(), cx);
            window.focus(&view.focus_handle(cx), cx);
            view
        });
        let window: AnyWindowHandle = handle.into();
        let vcx = VisualTestContext::from_window(window, cx);
        (handle, vcx, events, dir)
    }

    #[gpui::test]
    fn text_delivered_through_the_input_handler_filters_history_and_ctrl_u_clears(
        cx: &mut TestAppContext,
    ) {
        let (handle, mut vcx, _, _dir) = open_window(
            cx,
            "demo",
            &[
                ("demo", "git status", 10),
                ("demo", "sudo apt update", 20),
                ("demo", "docker ps", 30),
            ],
        );
        vcx.simulate_input("sud");
        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |win, _| {
            assert_eq!(win.query, "sud");
            let lines: Vec<&str> = win.entries.iter().map(|e| e.line.as_str()).collect();
            assert_eq!(lines, ["sudo apt update"]);
        });

        vcx.simulate_keystrokes("ctrl-u");
        root.read_with(&vcx, |win, _| {
            assert_eq!(win.query, "");
            let lines: Vec<&str> = win.entries.iter().map(|e| e.line.as_str()).collect();
            assert_eq!(lines, ["docker ps", "sudo apt update", "git status"]);
        });
    }

    #[gpui::test]
    fn backspace_deletes_highlighted_line_without_editing_query_and_held_backspace_is_ignored(
        cx: &mut TestAppContext,
    ) {
        let (handle, mut vcx, _, _dir) = open_window(
            cx,
            "demo",
            &[("demo", "ab-first", 10), ("demo", "ab-second", 20)],
        );
        vcx.simulate_input("ab");
        vcx.simulate_keystrokes("backspace");

        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |win, cx| {
            // The field left the query alone, and the highlighted entry was removed from history.
            assert_eq!(win.query, "ab");
            let lines: Vec<&str> = win.entries.iter().map(|e| e.line.as_str()).collect();
            assert_eq!(lines, ["ab-first"]);
            let stored = cx
                .global::<CommandHistory>()
                .search(Scope::Host("demo"), "");
            assert_eq!(stored.len(), 1);
            assert_eq!(stored[0].line, "ab-first");
        });

        // A held backspace must not delete the next line.
        vcx.update(|window, cx| {
            window.dispatch_event(
                gpui::PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: Keystroke {
                        modifiers: Modifiers::default(),
                        key: "backspace".into(),
                        key_char: None,
                    },
                    is_held: true,
                    prefer_character_input: false,
                }),
                cx,
            );
        });
        root.read_with(&vcx, |win, _| {
            assert_eq!(win.entries.len(), 1);
            assert_eq!(win.entries[0].line, "ab-first");
        });
    }

    #[gpui::test]
    fn arrows_enter_cmd_enter_and_escape_emit_the_right_events(cx: &mut TestAppContext) {
        let (handle, mut vcx, events, _dir) =
            open_window(cx, "demo", &[("demo", "first", 10), ("demo", "second", 20)]);
        // Newest first: ["second", "first"]. Move down to "first", then press Enter.
        vcx.simulate_keystrokes("down enter");
        assert_eq!(
            events.borrow().as_slice(),
            [HistoryWindowEvent::Put {
                line: "first".into(),
                run: false,
            }]
        );

        // Move up back to "second", then press Cmd+Enter to run it.
        vcx.simulate_keystrokes("up cmd-enter");
        assert_eq!(
            events.borrow().last(),
            Some(&HistoryWindowEvent::Put {
                line: "second".into(),
                run: true,
            })
        );

        vcx.simulate_keystrokes("escape");
        assert_eq!(events.borrow().last(), Some(&HistoryWindowEvent::Close));
        let _ = handle;
    }

    #[gpui::test]
    fn cmd_a_toggles_between_this_host_and_all_hosts(cx: &mut TestAppContext) {
        let (handle, mut vcx, _, _dir) = open_window(
            cx,
            "demo",
            &[("demo", "on-demo", 10), ("other", "on-other", 20)],
        );
        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |win, _| {
            assert!(!win.all);
            let lines: Vec<&str> = win.entries.iter().map(|e| e.line.as_str()).collect();
            assert_eq!(lines, ["on-demo"]);
        });

        vcx.simulate_keystrokes("cmd-a");
        root.read_with(&vcx, |win, _| {
            assert!(win.all);
            let lines: Vec<&str> = win.entries.iter().map(|e| e.line.as_str()).collect();
            assert_eq!(lines, ["on-other", "on-demo"]);
        });

        vcx.simulate_keystrokes("cmd-a");
        root.read_with(&vcx, |win, _| {
            assert!(!win.all);
            let lines: Vec<&str> = win.entries.iter().map(|e| e.line.as_str()).collect();
            assert_eq!(lines, ["on-demo"]);
        });
    }

    #[test]
    fn a_character_key_is_not_the_windows_to_read() {
        let typed = |key: &str| KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Default::default(),
                key: key.into(),
                key_char: Some(key.into()),
            },
            is_held: false,
            prefer_character_input: false,
        };
        assert_eq!(classify(&typed("s")), Key::Ignore);
        assert_eq!(classify(&typed("u")), Key::Ignore);
    }

    #[test]
    fn ago_names_the_biggest_whole_unit() {
        assert_eq!(ago(1000, 1000), "now");
        assert_eq!(ago(1000, 1000 - 59), "now");
        assert_eq!(ago(1000, 1000 - 60), "1m");
        assert_eq!(ago(10_000, 10_000 - 3600), "1h");
        assert_eq!(ago(1_000_000, 1_000_000 - 2 * 86_400), "2d");
        assert_eq!(ago(10_000_000, 10_000_000 - 2 * 604_800), "2w");
        // A clock that went backwards is not the future.
        assert_eq!(ago(10, 500), "now");
    }
}
