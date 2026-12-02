// Adapted from zeron crates/ui/src/shell/command_palette.rs (palette card, header, footer,
// overlay) (MIT).
//! The theme picker: fuzzy search over the bundled schemes with a colour strip per row.
//! Moving the highlight previews the scheme on the affected tabs; Enter keeps it, Escape
//! puts the saved one back. It sets the default scheme, or one host's.

use crate::theme::surface::{Fill, Ground, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Window, anchored, deferred, div, point, px,
};

use crate::hover::HoverFade as _;
use crate::picker::{Key, classify, rank_labels};
use crate::theme::themes::{self, Scheme};
use crate::theme::{Theme, hex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ThemeTarget {
    Default,
    Host(String),
}

/// What the theme picker asks its host (`Shell`) to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemePickerEvent {
    Preview {
        target: ThemeTarget,
        value: Option<String>,
    },
    Keep {
        target: ThemeTarget,
        value: Option<String>,
    },
    Revert {
        target: ThemeTarget,
        saved: Option<String>,
    },
}

#[derive(Debug, Clone, Copy)]
enum Choice {
    /// Host target only: drop the host's own scheme and follow the default.
    FollowDefault,
    Zeron,
    Scheme(&'static Scheme),
}

impl Choice {
    fn label(self, light: bool) -> String {
        match self {
            Choice::FollowDefault => "Use the default theme".into(),
            Choice::Zeron => themes::default_name(light).into(),
            Choice::Scheme(s) => s.name.clone(),
        }
    }

    /// The setting value this choice writes: `None` clears it.
    fn value(self) -> Option<String> {
        match self {
            Choice::FollowDefault | Choice::Zeron => None,
            Choice::Scheme(s) => Some(s.name.clone()),
        }
    }
}

fn choices(target: &ThemeTarget) -> Vec<Choice> {
    let mut out = Vec::with_capacity(themes::all().len() + 2);
    if matches!(target, ThemeTarget::Host(_)) {
        out.push(Choice::FollowDefault);
    }
    if matches!(target, ThemeTarget::Default) {
        out.push(Choice::Zeron);
    }
    out.extend(themes::all().iter().map(Choice::Scheme));
    out
}

/// The theme picker overlay entity: owns its query, active row, scroll state, drawing and key
/// handling.
pub struct ThemePicker {
    target: ThemeTarget,
    query: String,
    active: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The value before the picker opened, restored on Escape or overlay replacement.
    saved: Option<String>,
    /// The value currently previewed (starts as `saved`), kept on Enter.
    current: Option<String>,
    theme: Theme,
}

impl EventEmitter<ThemePickerEvent> for ThemePicker {}

impl Focusable for ThemePicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ThemePicker {
    pub fn new(
        target: ThemeTarget,
        saved: Option<String>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Self {
        let all = choices(&target);
        // Start on the current choice: for a host without its own theme that is "use the
        // default" (row 0); otherwise the row whose value matches.
        let active = all
            .iter()
            .position(|c| match c {
                Choice::FollowDefault => saved.is_none(),
                other => other.value() == saved,
            })
            .unwrap_or(0);
        let scroll = ScrollHandle::new();
        scroll.scroll_to_item(active);
        let current = saved.clone();
        Self {
            target,
            query: String::new(),
            active,
            focus: cx.focus_handle(),
            scroll,
            saved,
            current,
            theme,
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub(crate) fn revert_state(&self) -> (ThemeTarget, Option<String>) {
        (self.target.clone(), self.saved.clone())
    }

    fn matches(&self) -> Vec<Choice> {
        let all = choices(&self.target);
        let labels: Vec<String> = all.iter().map(|c| c.label(self.theme.light)).collect();
        rank_labels(&self.query, &labels)
            .into_iter()
            .map(|ix| all[ix])
            .collect()
    }

    fn preview_active(&mut self, cx: &mut Context<Self>) {
        let matches = self.matches();
        if let Some(choice) = matches.get(self.active).copied() {
            let value = choice.value();
            self.current = value.clone();
            cx.emit(ThemePickerEvent::Preview {
                target: self.target.clone(),
                value,
            });
        }
    }

    fn pick_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.active = row;
        let matches = self.matches();
        if let Some(choice) = matches.get(row).copied() {
            let value = choice.value();
            self.current = value.clone();
        }
        cx.emit(ThemePickerEvent::Keep {
            target: self.target.clone(),
            value: self.current.clone(),
        });
    }

    fn revert(&mut self, cx: &mut Context<Self>) {
        cx.emit(ThemePickerEvent::Revert {
            target: self.target.clone(),
            saved: self.saved.clone(),
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = classify(event);
        if key == Key::Ignore {
            return;
        }
        cx.stop_propagation();
        let count = self.matches().len();
        match key {
            Key::Move(delta) if count > 0 => {
                self.active = crate::tabs::step(self.active.min(count - 1), count, delta);
                self.scroll.scroll_to_item(self.active);
            }
            Key::Type(text) => {
                self.query.push_str(&text);
                self.active = 0;
            }
            Key::Erase => {
                self.query.pop();
                self.active = 0;
            }
            Key::Pick => {
                cx.emit(ThemePickerEvent::Keep {
                    target: self.target.clone(),
                    value: self.current.clone(),
                });
                return;
            }
            Key::Close => {
                self.revert(cx);
                return;
            }
            _ => return,
        }
        self.preview_active(cx);
        cx.notify();
    }
}

impl Render for ThemePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let viewport = window.viewport_size();
        let matches = self.matches();
        let active = self.active.min(matches.len().saturating_sub(1));
        let title = match &self.target {
            ThemeTarget::Default => "Default terminal theme".to_owned(),
            ThemeTarget::Host(alias) => format!("Theme for {alias}"),
        };
        let rows = matches.iter().enumerate().map(|(row, choice)| {
            let choice = *choice;
            div()
                .id(("theme", row))
                .mx(px(4.))
                .px(px(12.))
                .py(px(4.))
                .min_h(px(34.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .hover_fade(
                    format!("theme-{row}"),
                    gpui::transparent_black(),
                    t.row_active,
                )
                .when(row == active, |el| el.bg(t.row_active))
                .on_click(cx.listener(move |this, _, _, cx| this.pick_row(row, cx)))
                .child(swatch(choice, &t))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(t.text_on(Text::Main, Surface::on(Ground::Popup, Fill::Active)))
                        .child(SharedString::from(choice.label(t.light))),
                )
        });
        let query: SharedString = if self.query.is_empty() {
            format!("Search {} themes…", themes::all().len()).into()
        } else {
            self.query.clone().into()
        };
        let card = div()
            .id("theme-picker")
            .track_focus(&self.focus)
            .w(px(560.0_f32.min(f32::from(viewport.width) - 32.0)))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.revert(cx)))
            .child(
                div()
                    .px(px(16.))
                    .pt(px(12.))
                    .text_xs()
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child(SharedString::from(title)),
            )
            .child(
                div()
                    .min_h(px(40.))
                    .px(px(16.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(t.hairline)
                    .text_size(px(14.))
                    .when(self.query.is_empty(), |el| {
                        el.text_color(t.text_on(Text::Placeholder, Surface::POPUP))
                    })
                    .child(query),
            )
            .child(
                div()
                    .id("theme-results")
                    .py(px(8.))
                    .max_h(px((f32::from(viewport.height) - 180.0).clamp(100.0, 360.0)))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(t.hairline)
                    .text_size(px(10.))
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child("↑ ↓ preview · ↵ keep · Esc revert"),
            );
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
    }
}

/// A small sample of the scheme: its background with "Aa" in its foreground and six of its
/// ANSI colours. The follow-default choice shows an empty outline.
fn swatch(choice: Choice, t: &Theme) -> impl IntoElement + use<> {
    let (bg, fg, colors) = match choice {
        Choice::FollowDefault => {
            return div()
                .flex_none()
                .w(px(96.))
                .h(px(22.))
                .rounded(px(5.))
                .border_1()
                .border_color(t.border);
        }
        Choice::Zeron => (
            t.terminal_background,
            t.text_on(Text::Main, Surface::TERMINAL),
            {
                let ansi = t.terminal(13.0, None).ansi;
                [ansi[1], ansi[2], ansi[3], ansi[4], ansi[5], ansi[6]]
            },
        ),
        Choice::Scheme(s) => (
            hex(s.background),
            hex(s.foreground),
            [
                s.ansi[1], s.ansi[2], s.ansi[3], s.ansi[4], s.ansi[5], s.ansi[6],
            ]
            .map(hex),
        ),
    };
    div()
        .flex_none()
        .w(px(96.))
        .h(px(22.))
        .px(px(6.))
        .rounded(px(5.))
        .border_1()
        .border_color(t.border)
        .bg(bg)
        .flex()
        .items_center()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(fg)
                .mr(px(2.))
                .child("Aa"),
        )
        .children(
            colors
                .into_iter()
                .map(|c| div().size(px(7.)).rounded_full().bg(c)),
        )
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{
        AnyWindowHandle, Focusable as _, KeyDownEvent, Keystroke, Modifiers, PlatformInput,
        TestAppContext, VisualTestContext, WindowHandle,
    };

    use super::{ThemePicker, ThemePickerEvent, ThemeTarget};
    use crate::theme::{Theme, themes};

    /// The labels of the choices the query leaves, best first.
    fn match_labels(picker: &ThemePicker) -> Vec<String> {
        picker
            .matches()
            .into_iter()
            .map(|c| c.label(picker.theme.light))
            .collect()
    }

    fn open_picker(
        cx: &mut TestAppContext,
        target: ThemeTarget,
        saved: Option<String>,
    ) -> (
        WindowHandle<ThemePicker>,
        VisualTestContext,
        Rc<RefCell<Vec<ThemePickerEvent>>>,
    ) {
        let events: Rc<RefCell<Vec<ThemePickerEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let handle = cx.add_window(|window, cx| {
            let entity = cx.entity();
            cx.subscribe(&entity, move |_, _, event: &ThemePickerEvent, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
            let view = ThemePicker::new(target, saved, Theme::zeron_dark(), cx);
            window.focus(&view.focus_handle(cx), cx);
            view
        });
        let window: AnyWindowHandle = handle.into();
        let vcx = VisualTestContext::from_window(window, cx);
        (handle, vcx, events)
    }

    fn key_down(key: &str, key_char: Option<&str>) -> PlatformInput {
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke {
                modifiers: Modifiers::default(),
                key: key.into(),
                key_char: key_char.map(Into::into),
            },
            is_held: false,
            prefer_character_input: false,
        })
    }

    #[gpui::test]
    fn opens_on_saved_choice_for_default_and_host_targets(cx: &mut TestAppContext) {
        let third_name = themes::all()[2].name.clone();

        let (handle, mut vcx, _) = open_picker(cx, ThemeTarget::Default, None);
        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |picker, _| {
            assert_eq!(picker.active, 0);
            assert_eq!(match_labels(picker)[0], themes::default_name(false));
        });

        let (handle, mut vcx, _) = open_picker(cx, ThemeTarget::Default, Some(third_name.clone()));
        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |picker, _| {
            // Row 0 is the built-in default; bundled schemes start at row 1.
            assert_eq!(picker.active, 3);
            assert_eq!(match_labels(picker)[picker.active], third_name);
        });

        let (handle, mut vcx, _) = open_picker(cx, ThemeTarget::Host("prod".into()), None);
        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |picker, _| {
            assert_eq!(picker.active, 0);
            assert_eq!(match_labels(picker)[0], "Use the default theme");
        });

        let (handle, mut vcx, _) = open_picker(
            cx,
            ThemeTarget::Host("prod".into()),
            Some(third_name.clone()),
        );
        let root = handle.root(&mut vcx).expect("root");
        root.read_with(&vcx, |picker, _| {
            assert_eq!(picker.active, 3);
            assert_eq!(match_labels(picker)[picker.active], third_name);
        });
    }

    #[gpui::test]
    fn arrows_preview_enter_keeps_and_escape_reverts(cx: &mut TestAppContext) {
        let first = themes::all()[0].name.clone();
        let second = themes::all()[1].name.clone();
        let (handle, mut vcx, events) = open_picker(cx, ThemeTarget::Default, None);

        vcx.simulate_keystrokes("down");
        assert_eq!(
            events.borrow().last(),
            Some(&ThemePickerEvent::Preview {
                target: ThemeTarget::Default,
                value: Some(first.clone()),
            })
        );

        vcx.simulate_keystrokes("down");
        assert_eq!(
            events.borrow().last(),
            Some(&ThemePickerEvent::Preview {
                target: ThemeTarget::Default,
                value: Some(second),
            })
        );

        vcx.simulate_keystrokes("up");
        assert_eq!(
            events.borrow().last(),
            Some(&ThemePickerEvent::Preview {
                target: ThemeTarget::Default,
                value: Some(first.clone()),
            })
        );

        vcx.simulate_keystrokes("enter");
        assert_eq!(
            events.borrow().last(),
            Some(&ThemePickerEvent::Keep {
                target: ThemeTarget::Default,
                value: Some(first),
            })
        );

        vcx.simulate_keystrokes("escape");
        assert_eq!(
            events.borrow().last(),
            Some(&ThemePickerEvent::Revert {
                target: ThemeTarget::Default,
                saved: None,
            })
        );
        let _ = handle;
    }

    #[gpui::test]
    fn typing_filters_and_previews_top_match_and_backspace_restores(cx: &mut TestAppContext) {
        let target_name = themes::all()[5].name.clone();
        let prefix: String = target_name.chars().take(5).collect();
        let (handle, mut vcx, events) = open_picker(cx, ThemeTarget::Default, None);
        let root = handle.root(&mut vcx).expect("root");

        for ch in prefix.chars() {
            let s = ch.to_string();
            vcx.update(|window, cx| {
                window.dispatch_event(key_down(&s, Some(&s)), cx);
            });
        }

        let top_after_type = root.read_with(&vcx, |picker, _| {
            assert_eq!(picker.query, prefix);
            assert_eq!(picker.active, 0);
            let labels = match_labels(picker);
            assert!(!labels.is_empty());
            labels[0].clone()
        });
        assert_eq!(
            events.borrow().last(),
            Some(&ThemePickerEvent::Preview {
                target: ThemeTarget::Default,
                value: (top_after_type != themes::default_name(false)).then_some(top_after_type),
            })
        );

        vcx.simulate_keystrokes("backspace");
        root.read_with(&vcx, |picker, _| {
            assert_eq!(picker.query, &prefix[..prefix.len() - 1]);
            assert_eq!(picker.active, 0);
        });
    }

    #[gpui::test]
    fn host_target_follow_default_clears_host_theme(cx: &mut TestAppContext) {
        let saved_name = themes::all()[0].name.clone();
        let (handle, mut vcx, events) =
            open_picker(cx, ThemeTarget::Host("prod".into()), Some(saved_name));
        // Starts on row 1 (first bundled scheme); pressing up selects row 0 ("Use the default theme").
        vcx.simulate_keystrokes("up enter");
        assert_eq!(
            events.borrow().as_slice(),
            [
                ThemePickerEvent::Preview {
                    target: ThemeTarget::Host("prod".into()),
                    value: None,
                },
                ThemePickerEvent::Keep {
                    target: ThemeTarget::Host("prod".into()),
                    value: None,
                },
            ]
        );
        let _ = handle;
    }
}
