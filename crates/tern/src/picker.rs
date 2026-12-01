// Adapted from zeron crates/ui/src/shell/command_palette.rs (palette card, header, footer,
// overlay) and crates/engine/src/repos.rs (nucleo ranking) (MIT).
//! The host picker (⌘T): type to fuzzy-filter tern's connections, Enter connects. An empty query
//! lists recents first; text that matches nothing connects as a typed target.

use crate::hover::HoverFade as _;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, Div, ElementId, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Role, ScrollHandle, SharedString, Size,
    Stateful, StatefulInteractiveElement, Styled, Window, actions, anchored, deferred, div, point,
    px,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use tern_ssh::HostEntry;

use crate::empty_state;
use crate::host_description::HostDescription;
use crate::prod_mark;
use crate::shell::Shell;
use crate::shell::connections_ui::button;
use crate::theme::surface::{Fill, Ground};
use crate::theme::{Surface, Text, Theme};

actions!(tern, [ToggleHostPicker]);

pub struct Picker {
    /// Set when the host chosen opens in a new pane on this side of the focused one, instead
    /// of in its own tab.
    split: Option<crate::split::Direction>,
    query: String,
    active: usize,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl Picker {
    pub fn for_split(side: crate::split::Direction, cx: &mut App) -> Self {
        Self {
            split: Some(side),
            ..Self::new(cx)
        }
    }

    pub fn new(cx: &mut App) -> Self {
        Self {
            split: None,
            query: String::new(),
            active: 0,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn query(&self) -> &str {
        &self.query
    }
}

/// What a keystroke does to an open picker.
#[derive(Debug, PartialEq, Eq)]
pub enum Key {
    Move(isize),
    Pick,
    Close,
    Erase,
    Type(String),
    Ignore,
}

/// Arrows and readline's ⌃N/⌃P move, as in zeron's `classify_key`; any other keystroke that
/// produces text without ⌘ or ⌃ is typed into the query.
pub fn classify(event: &KeyDownEvent) -> Key {
    let ks = &event.keystroke;
    let mods = &ks.modifiers;
    match ks.key.as_str() {
        "up" => Key::Move(-1),
        "down" => Key::Move(1),
        "p" if mods.control => Key::Move(-1),
        "n" if mods.control => Key::Move(1),
        "enter" => Key::Pick,
        "escape" => Key::Close,
        "backspace" => Key::Erase,
        _ if mods.platform || mods.control => Key::Ignore,
        _ => match &ks.key_char {
            Some(text) if !text.chars().any(char::is_control) => Key::Type(text.clone()),
            _ => Key::Ignore,
        },
    }
}

/// What the picker lists: the ranked matches for a query; with none typed, the recent hosts
/// (newest first) and then everyone else in list order. `labels[i]` and `aliases[i]` describe
/// host `i`.
pub fn order(query: &str, labels: &[String], aliases: &[&str], recent: &[&str]) -> Vec<usize> {
    if !query.trim().is_empty() {
        return rank_named(query, aliases, labels);
    }
    let mut out: Vec<usize> = recent
        .iter()
        .filter_map(|r| aliases.iter().position(|a| a == r))
        .collect();
    let rest: Vec<usize> = (0..labels.len()).filter(|i| !out.contains(i)).collect();
    out.extend(rest);
    out
}

/// Hosts whose name matches come first (best first), then the ones that only match through
/// their address, group or tags, so a tag never outranks a host named for the query.
pub fn rank_named<N: AsRef<str>, L: AsRef<str>>(
    query: &str,
    names: &[N],
    labels: &[L],
) -> Vec<usize> {
    let mut out = rank_labels(query, names);
    let by_name = out.clone();
    out.extend(
        rank_labels(query, labels)
            .into_iter()
            .filter(|ix| !by_name.contains(ix)),
    );
    out
}

/// Fuzzy-ranks any labels: indices of the matches, best first, input order on an empty
/// query or a tie.
pub fn rank_labels<S: AsRef<str>>(query: &str, labels: &[S]) -> Vec<usize> {
    if query.trim().is_empty() {
        return (0..labels.len()).collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(u32, usize)> = labels
        .iter()
        .enumerate()
        .filter_map(|(ix, label)| {
            pattern
                .score(Utf32Str::new(label.as_ref(), &mut buf), &mut matcher)
                .map(|score| (score, ix))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, ix)| ix).collect()
}

impl Shell {
    /// A listed host picked, with ↩ or a click: it opens in the new Pane when the picker was
    /// opened for a split. Otherwise the Pane the host's row takes its state from comes to the
    /// front, and a host with no Pane opens a new Tab (see `connect_host`).
    pub(crate) fn pick_host(
        &mut self,
        host: &HostEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let split = self.picker_mut().and_then(|p| p.split);
        self.close_picker(window, cx);
        let Some(side) = split else {
            return self.connect_host(host, window, cx);
        };
        if let Some(pane) = self.focused_pane() {
            self.split_with_host(pane, side, host, window, cx);
        }
    }

    /// A listed Host picked by its name, as a click on its row does: the row finds the Host it
    /// was drawn for by name, not by its place, which may have moved since the frame.
    pub(crate) fn pick_host_named(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, host)) = self.host_named(name, cx) {
            self.pick_host(&host, window, cx);
        }
    }

    pub fn on_picker_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = classify(event);
        if key == Key::Ignore {
            return;
        }
        cx.stop_propagation();
        let matches = self.picker_matches(cx);
        let query = self.picker_query();
        let Some(picker) = self.picker_mut() else {
            return;
        };
        match key {
            Key::Move(delta) => {
                if !matches.is_empty() {
                    picker.active = crate::tabs::step(picker.active, matches.len(), delta);
                    picker.scroll.scroll_to_item(picker.active);
                }
            }
            Key::Type(text) => {
                picker.query.push_str(&text);
                picker.active = 0;
            }
            Key::Erase => {
                picker.query.pop();
                picker.active = 0;
            }
            Key::Pick => {
                let split = picker.split;
                let chosen = matches
                    .get(picker.active)
                    .map(|&ix| self.hosts(cx)[ix].clone());
                if let Some(host) = chosen {
                    return self.pick_host(&host, window, cx);
                }
                self.close_picker(window, cx);
                let text = query.trim();
                if text.is_empty() {
                    return;
                }
                // Nothing listed matches: treat the text as a target, so `user@host:port` and
                // `~/.ssh/config` aliases that were never imported still connect.
                match (split, self.focused_pane()) {
                    (Some(side), Some(pane)) => {
                        self.split_with_target(pane, side, text, window, cx)
                    }
                    (Some(_), None) => {}
                    (None, _) => self.connect_target(text, window, cx),
                }
                return;
            }
            Key::Close => return self.close_picker(window, cx),
            Key::Ignore => {}
        }
        cx.notify();
    }
}

/// A Host's row as the host picker and the Start page's recent list both draw it. Its sizes are
/// named here once; the Start page counts how many rows fit from the same constants.
pub(crate) mod row {
    pub const PAD_X: f32 = 12.;
    pub const PAD_Y: f32 = 4.;
    /// At least this tall: a `text_sm` line with `PAD_Y` above and below is a little taller.
    pub const MIN_HEIGHT: f32 = 30.;
    pub const RADIUS: f32 = 10.;
    /// Between the name with its mark and the address.
    pub const GAP: f32 = 10.;
}

/// One Host's row: its name, then the `PROD` mark when it is prod, then its address. The row sits
/// on `ground`: its texts are asked at rest and under the pointer, and it takes the active fill
/// under the pointer, which the picker also lays on the row its arrows reached. A name too long
/// for the row ends in an ellipsis; the mark keeps its width. The caller sets the click, the
/// margin and anything that follows the address.
pub(crate) fn host_row(
    id: impl Into<ElementId>,
    hover_key: String,
    host: &HostDescription,
    active: bool,
    ground: Ground,
    t: &Theme,
) -> Stateful<Div> {
    let rest = Surface::on(ground, Fill::None);
    let pointed = Surface::on(ground, Fill::Active);
    let fill = t.layer(Fill::Active);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(host.label())
        .px(px(row::PAD_X))
        .py(px(row::PAD_Y))
        .min_h(px(row::MIN_HEIGHT))
        .rounded(px(row::RADIUS))
        .flex()
        .items_center()
        .gap(px(row::GAP))
        .cursor_pointer()
        .hover_fade(hover_key, gpui::transparent_black(), fill)
        .when(active, |el| el.bg(fill))
        .child(
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(prod_mark::GAP))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_on_hover(Text::Main, rest, pointed))
                        .child(SharedString::from(host.name.clone())),
                )
                .when(host.prod, |el| el.child(prod_mark::mark(t))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(t.text_on_hover(Text::Muted, rest, pointed))
                .child(SharedString::from(host.address.clone())),
        )
}

/// Results list height: zeron's `palette_results_height`.
pub(crate) fn results_height(viewport: Size<Pixels>) -> f32 {
    (f32::from(viewport.height) - 180.0).clamp(100.0, 360.0)
}

/// `hosts[i]` describes the window's Saved connection `i`.
pub fn render(
    picker: &Picker,
    hosts: &[HostDescription],
    matches: &[usize],
    recent: &[String],
    viewport: Size<Pixels>,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let popup = Surface::on(Ground::Popup, Fill::None);
    let active_row = Surface::on(Ground::Popup, Fill::Active);
    let active = picker.active.min(matches.len().saturating_sub(1));
    let rows = matches.iter().enumerate().map(|(row, &ix)| {
        let host = &hosts[ix];
        // The row picks the Host it was drawn for, found by its name, not by its place.
        let name = host.name.clone();
        host_row(
            ("pick", row),
            format!("pick-{row}"),
            host,
            row == active,
            Ground::Popup,
            t,
        )
        .mx(px(4.))
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.pick_host_named(&name, window, cx);
        }))
        .when(
            picker.query.is_empty() && recent.contains(&host.name),
            |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(t.text_on(Text::Secondary, active_row))
                        .child("Recent"),
                )
            },
        )
    });
    let query: SharedString = if picker.query.is_empty() {
        "Connect to a host…".into()
    } else {
        picker.query.clone().into()
    };
    let card = div()
        .id("host-picker")
        .track_focus(&picker.focus)
        .w(px(560.0_f32.min(f32::from(viewport.width) - 32.0)))
        .flex()
        .flex_col()
        .rounded(px(16.))
        .border_1()
        .border_color(t.border)
        .bg(t.popup)
        .text_color(t.text_on(Text::Main, popup))
        .on_key_down(cx.listener(Shell::on_picker_key))
        .on_mouse_down_out(cx.listener(|shell, _, window, cx| shell.close_picker(window, cx)))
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
                        .truncate()
                        .text_size(px(14.))
                        .when(picker.query.is_empty(), |el| {
                            el.text_color(t.text_on(Text::Placeholder, popup))
                        })
                        .child(query),
                )
                .child(kbd(
                    SharedString::from(crate::keymap::badge(
                        cx.global::<crate::keymap::Keymap>()
                            .combo(crate::keymap::ShortcutId::HostPicker),
                    )),
                    t,
                    &[KEY_CHIP],
                )),
        )
        .child(
            div()
                .id("picker-results")
                .py(px(8.))
                .max_h(px(results_height(viewport)))
                .overflow_y_scroll()
                .track_scroll(&picker.scroll)
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(rows)
                .when(matches.is_empty(), |el| {
                    if empty_state::picker_is_empty(&picker.query, hosts.len(), matches.len()) {
                        return el.child(
                            div().py(px(24.)).child(
                                empty_state::view(t, popup, empty_state::HOSTS, "No hosts yet.")
                                    .gap(px(12.))
                                    .child(
                                        button("picker-empty-new", "New connection", true, t)
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.close_picker(w, cx);
                                                s.open_form(None, None, w, cx);
                                            })),
                                    ),
                            ),
                        );
                    }
                    el.child(
                        div()
                            .py(px(24.))
                            .flex()
                            .justify_center()
                            .text_sm()
                            .text_color(t.text_on(Text::Muted, popup))
                            .child(SharedString::from(format!(
                                "No hosts match. Enter connects to \"{}\".",
                                picker.query.trim()
                            ))),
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
                .items_center()
                .gap(px(12.))
                .child(hint("↑ ↓", "Navigate", t))
                .child(hint("↵", "Connect", t))
                .child(hint("Esc", "Close", t)),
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
    .into_any_element()
}

/// A key chip on a popup: the hover fill laid on what it sits on.
pub(crate) const KEY_CHIP: Surface = Surface::on(Ground::Popup, Fill::Hover);

/// A key chip's words, drawn in turn on each of `on`, the surfaces of the chip itself.
pub(crate) fn kbd_color(t: &Theme, on: &[Surface]) -> gpui::Hsla {
    t.text_on_each(Text::Muted, on)
}

/// A key chip, its fill and words on each of `on`, the surfaces of the chip itself (its hover
/// fill over what it sits on, at rest and under the pointer).
pub(crate) fn kbd(keys: SharedString, t: &Theme, on: &[Surface]) -> impl IntoElement + use<> {
    div()
        .px(px(5.))
        .rounded(px(4.))
        .bg(t.row_hover)
        .text_size(px(10.))
        .text_color(kbd_color(t, on))
        .child(keys)
}

pub(crate) fn hint(keys: &'static str, label: &'static str, t: &Theme) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(kbd(keys.into(), t, &[KEY_CHIP]))
        .child(
            div()
                .text_size(px(10.))
                .text_color(t.text_on(Text::Muted, Surface::on(Ground::Popup, Fill::None)))
                .child(label),
        )
}

#[cfg(test)]
mod tests {
    use super::order;
    use crate::connections::Connection;
    use crate::sidebar::search_label;

    fn host(name: &str, host: &str) -> Connection {
        Connection {
            name: name.into(),
            host: host.into(),
            port: 22,
            user: "deploy".into(),
            ..Connection::default()
        }
    }

    fn hosts() -> Vec<Connection> {
        vec![
            host("grape", "203.0.113.40"),
            host("strong-b", "192.168.1.40"),
            host("grape-2", "203.0.113.41"),
            host("tino_charge", "10.0.0.7"),
        ]
    }

    /// What the picker lists for `query` with no recent Hosts, matched as the picker matches.
    fn rank(query: &str, hosts: &[Connection]) -> Vec<usize> {
        let labels: Vec<String> = hosts.iter().map(search_label).collect();
        let names: Vec<&str> = hosts.iter().map(|c| c.name.as_str()).collect();
        order(query, &labels, &names, &[])
    }

    #[test]
    fn empty_query_keeps_config_order() {
        assert_eq!(rank("", &hosts()), vec![0, 1, 2, 3]);
        assert_eq!(rank("  ", &hosts()), vec![0, 1, 2, 3]);
    }

    #[test]
    fn fuzzy_query_finds_scattered_letters_and_drops_the_rest() {
        // "stb" is not a substring of anything; only a fuzzy match finds strong-b.
        assert_eq!(rank("stb", &hosts()), vec![1]);
        assert_eq!(rank("tch", &hosts()), vec![3]);
    }

    #[test]
    fn address_is_searchable() {
        assert_eq!(rank("113.41", &hosts()), vec![2]);
    }

    #[test]
    fn better_match_ranks_first_regardless_of_config_order() {
        // Both match "strong"; the scattered one is listed first, the contiguous one wins.
        let hosts = vec![
            host("s-t-r-o-n-g", "10.0.0.1"),
            host("strong-b", "10.0.0.2"),
        ];
        assert_eq!(rank("strong", &hosts), vec![1, 0]);
    }

    #[test]
    fn an_empty_query_lists_recents_first_then_the_rest_in_order() {
        let hosts = hosts();
        let labels: Vec<String> = hosts.iter().map(search_label).collect();
        let aliases: Vec<&str> = hosts.iter().map(|h| h.name.as_str()).collect();
        // newest first; "gone" no longer exists and is skipped
        let recent = ["tino_charge", "gone", "grape"];
        assert_eq!(order("", &labels, &aliases, &recent), vec![3, 0, 1, 2]);
        assert_eq!(order("", &labels, &aliases, &[]), vec![0, 1, 2, 3]);
        // A query ignores recency and ranks.
        assert_eq!(order("stb", &labels, &aliases, &recent), vec![1]);
    }
}
