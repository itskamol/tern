// Adapted from zeron crates/ui/src/shell.rs (render_chat_row, sidebar footer) and
// crates/ui/src/shell/sidebar_sections.rs + spaces.rs (section header, project header) (MIT).
//! The host list, laid out as zeron's sidebar: a header with +, a search box, the Saved
//! connections as one-line rows (ungrouped first, then a collapsible folder for each group), and
//! a footer with the Sync pill and settings. Every row action lives in the menu a right-click or
//! a control-click opens.

use crate::theme::surface::{Fill, Ground, Mark, Surface, Text};

use crate::command_button::CommandButton as _;
use crate::hover::Accessible as _;
use crate::hover::HoverFade as _;
use crate::keymap::ShortcutId;
use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Transformation, div,
    percentage, px,
};

use crate::chrome_list::{
    ChromeList, DOT_SLOT, GROUP_INDENT, HostRow, LIST_PAD_X, NAME_MAX, NAME_SIZE, ROW_GAP,
    ROW_PAD_X, RowFill, SyncPill,
};
use crate::connections::{Connection, Spot};
use crate::host_description::{HostDescription, format_address, shorten};
use crate::icons::{self, icon};
use crate::indicator::Dot;
use crate::prod_mark;
use crate::shell::Shell;
use crate::status_dot;
use crate::text_input::TextInput;
use crate::theme::Theme;
pub(crate) use drag::DraggedHost;
use drag::{drop_line, spring_load};

/// What the sidebar draws: the precomputed chrome list, its width, and the search box entity.
pub struct SidebarState<'a> {
    pub list: &'a ChromeList,
    pub width: f32,
    pub search: &'a Entity<TextInput>,
}

/// How the Saved section is laid out: ungrouped hosts first, then one folder per group.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    pub ungrouped: Vec<usize>,
    pub groups: Vec<(String, Vec<usize>)>,
}

/// Groups sorted by name (case-insensitive); hosts keep their saved order inside each.
pub fn layout(connections: &[Connection]) -> Layout {
    let mut ungrouped = Vec::new();
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (ix, c) in connections.iter().enumerate() {
        match c.group.as_deref() {
            None => ungrouped.push(ix),
            Some(name) => match groups.iter_mut().find(|(g, _)| g == name) {
                Some((_, rows)) => rows.push(ix),
                None => groups.push((name.to_owned(), vec![ix])),
            },
        }
    }
    groups.sort_by_key(|(name, _)| name.to_lowercase());
    Layout { ungrouped, groups }
}

/// The group names in use, for the form's suggestions.
pub fn group_names(connections: &[Connection]) -> Vec<String> {
    layout(connections)
        .groups
        .into_iter()
        .map(|(g, _)| g)
        .collect()
}

/// What the search matches a connection against: name, address, group and tags.
pub fn search_label(connection: &Connection) -> String {
    format!(
        "{} {} {} {}",
        connection.name,
        format_address(Some(&connection.user), &connection.host, connection.port),
        connection.group.as_deref().unwrap_or_default(),
        connection.tags.join(" ")
    )
}

/// Connections matching `query`, best first (the ranking the host picker uses).
pub fn search(query: &str, connections: &[Connection]) -> Vec<usize> {
    let labels: Vec<String> = connections.iter().map(search_label).collect();
    let names: Vec<&str> = connections.iter().map(|c| c.name.as_str()).collect();
    crate::picker::rank_named(query, &names, &labels)
}

pub fn render(
    s: &SidebarState<'_>,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let mut list = div()
        .id("hosts")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .px(px(LIST_PAD_X));
    let sidebar = &s.list.sidebar;
    let meta_size = sidebar.meta_size;
    if sidebar.searching {
        let mut body = div().pt(px(8.)).flex().flex_col().gap(px(2.));
        for item in &sidebar.ungrouped {
            body = body.child(row("found", item, s.list.host(item), meta_size, t, cx));
        }
        list = list.child(body);
        if sidebar.ungrouped.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .pt(px(12.))
                    .text_size(px(12.))
                    .text_color(colors::no_match(t))
                    .child("No hosts match"),
            );
        }
    } else if !s.list.hosts.is_empty() {
        let mut body = div().pt(px(4.)).flex().flex_col().gap(px(2.));
        for item in &sidebar.ungrouped {
            body = body.child(row("host", item, s.list.host(item), meta_size, t, cx));
        }
        list = list.child(body);
        for (n, group) in sidebar.groups.iter().enumerate() {
            let toggled = group.name.clone();
            let into = Spot::EndOf(Some(group.name.clone()));
            let drop_fill = t.layer(Fill::DropTarget);
            let header = section_header(
                ("group-header", n),
                SharedString::from(format!("{} · {}", group.name, group.count)),
                group.folded,
                true,
                t,
                cx,
                move |shell, cx| shell.toggle_group(&toggled, cx),
            )
            .role(Role::Button)
            .aria_label(a11y::group_label(&group.name, group.count, group.folded))
            .aria_expanded(!group.folded)
            .drag_over::<DraggedHost>(move |s, _, _, _| s.bg(drop_fill))
            .on_drop(cx.listener(move |shell, from: &DraggedHost, _, cx| {
                shell.move_host(from.ix, &into, cx);
            }));
            list = list.child(if group.folded {
                spring_load(header, group.name.clone(), cx)
            } else {
                header
            });
            if !group.rows.is_empty() {
                let mut body = div()
                    .pt(px(4.))
                    .pl(px(GROUP_INDENT))
                    .flex()
                    .flex_col()
                    .gap(px(2.));
                for item in &group.rows {
                    body = body.child(row("host", item, s.list.host(item), meta_size, t, cx));
                }
                list = list.child(body);
            }
        }
    }
    if s.list.hosts.is_empty() {
        list = list.child(empty_state(t, cx));
    }
    div()
        .w(px(s.width))
        .flex_none()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(header(t, cx))
        .child(search_field(s.search, t, cx))
        .child(list)
        .child(footer(&s.list.sync_pill, t, cx))
}

/// First run: no hosts, so say how to get some (the main panel shows the same two buttons).
fn empty_state(t: &Theme, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    div()
        .px(px(8.))
        .pt(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(crate::empty_state::view(
            t,
            Surface::WINDOW,
            crate::empty_state::HOSTS,
            "No hosts yet.",
        ))
        .child(
            div()
                .id("empty-new")
                .role(Role::Button)
                .aria_label("New connection")
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(px(13.))
                .bg(t.layer(Fill::Accent))
                .text_color(t.text_on(Text::OnAccent, Surface::on(Ground::Window, Fill::Accent)))
                .on_click(cx.listener(|s, _, w, cx| s.open_form(None, None, w, cx)))
                .child("New connection"),
        )
        .child(
            div()
                .id("empty-import")
                .role(Role::Button)
                .aria_label("Import from SSH config")
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(px(13.))
                .hover_fade(
                    "import-ssh-config",
                    t.layer(Fill::Hover),
                    t.layer(Fill::Active),
                )
                .text_color(t.text_on_hover(
                    Text::Main,
                    Surface::on(Ground::Window, Fill::Hover),
                    Surface::on(Ground::Window, Fill::Active),
                ))
                .on_click(cx.listener(|s, _, w, cx| s.open_import(w, cx)))
                .child("Import from ~/.ssh/config…"),
        )
}

/// zeron's `search_input_frame` (10 x 6 padding, 8 radius, 4 % ink) with a 13 pt magnifier.
fn search_field(
    input: &Entity<TextInput>,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    div().px(px(8.)).pb(px(4.)).child(
        div()
            .px(px(10.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(t.layer(Fill::Field))
            .text_size(px(13.))
            .on_key_down(cx.listener(Shell::on_search_key))
            .child(
                icon(icons::SEARCH)
                    .size(px(13.))
                    .text_color(t.mark_on(Mark::Icon, Surface::SEARCH_FIELD)),
            )
            .child(div().flex_1().min_w_0().child(input.clone())),
    )
}

/// zeron's project-header row: the title and a 24 pt + button.
fn header(t: &Theme, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    div()
        .px(px(16.))
        .pt(px(8.))
        .pb(px(4.))
        .h(px(37.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(colors::title(t))
                .child("Hosts"),
        )
        .child(
            icon_button("new-connection", icons::PLUS, 24., 16., t)
                .command_button(ShortcutId::NewConnection, t)
                .on_click(cx.listener(|s, _, w, cx| s.open_form(None, None, w, cx))),
        )
}

/// A section label with zeron's collapse chevron (12 pt, rotated a quarter turn when open).
/// A group is the same header, indented.
fn section_header(
    id: impl Into<gpui::ElementId>,
    label: SharedString,
    collapsed: bool,
    nested: bool,
    t: &Theme,
    cx: &mut Context<Shell>,
    on_toggle: impl Fn(&mut Shell, &mut Context<Shell>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let label_color = colors::section_label(t);
    // A group's header a dragged Host would land on: secondary cannot hold on the accent.
    let on_drop = t.text_on(Text::Main, Surface::on(Ground::Window, Fill::DropTarget));
    let id = id.into();
    let group = SharedString::from(format!("{id:?}"));
    div()
        .id(id)
        .group(group.clone())
        .mt(px(if nested { 4. } else { 12. }))
        .h(px(28.))
        .px(px(8.))
        .when(nested, |el| el.ml(px(GROUP_INDENT)))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .on_click(cx.listener(move |s, _, _, cx| on_toggle(s, cx)))
        .child(
            icon(icons::CHEVRON_RIGHT)
                .size(px(12.))
                .text_color(label_color)
                .group_drag_over::<DraggedHost>(group.clone(), move |s| s.text_color(on_drop))
                .with_transformation(Transformation::rotate(percentage(if collapsed {
                    0.0
                } else {
                    0.25
                }))),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(label_color)
                .group_drag_over::<DraggedHost>(group, move |s| s.text_color(on_drop))
                .child(label),
        )
}

/// The leading 13 pt slot: a 6 pt dot for the Host's state, none when it has no Session.
fn status_slot(
    ix: usize,
    status: Option<Dot>,
    filled: bool,
    t: &Theme,
) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .size(px(DOT_SLOT))
        .flex()
        .items_center()
        .justify_center()
        .when_some(status, |el, dot| {
            el.child(status_dot::draw(
                SharedString::from(format!("host-dot-{ix}")),
                dot,
                crate::theme::fit(DOT_SLOT, status_dot::SIZE),
                colors::row_dot(t, dot, filled),
            ))
        })
}

/// One host on one line: dot, name, the address at the end. As in Finder's and Mail's
/// sidebars (HIG: Sidebars) pointing at a row changes nothing; only the active or keyboard-
/// selected host is filled, and its actions are in the menu a secondary click opens.
fn row(
    scope: &'static str,
    host_row: &HostRow,
    host: &HostDescription,
    meta_size: f32,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let ix = host_row.ix;
    let status = host.state;
    let active = host_row.fill == RowFill::Keyboard;
    let selected = host_row.fill == RowFill::Selected;
    let filled = active || selected;
    let name = SharedString::from(host_row.name.clone());
    let dragged = DraggedHost {
        ix,
        label: SharedString::from(shorten(&host.name, NAME_MAX)),
        background: t.popup,
        color: t.text_on(Text::Main, Surface::POPUP),
    };
    let accent = t.accent;
    // A click finds its Host by this name, not by its place: the list may change before it.
    let host_name = host.name.clone();
    let right_click_name = host.name.clone();
    div()
        .id((scope, ix))
        .role(Role::Button)
        .aria_label(a11y::row_label(host))
        .relative()
        .h(px(29.))
        .px(px(ROW_PAD_X))
        .rounded(px(8.))
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
        .when(filled, |el| el.bg(colors::row_fill(t)))
        // Control-click is the secondary click on a Mac with one button.
        .on_click(cx.listener(move |shell, e: &gpui::ClickEvent, window, cx| {
            let Some((at, host)) = shell.host_named(&host_name, cx) else {
                return;
            };
            if e.modifiers().control {
                shell.open_host_menu(&host, at, e.position(), cx);
            } else {
                shell.connect_host(&host, window, cx);
            }
        }))
        // Only the full list reorders: a search result's place says nothing about the order.
        .when(scope == "host", |el| {
            el.on_drag(dragged, |host, _, _, cx| cx.new(|_| host.clone()))
                .drag_over::<DraggedHost>(move |s, from, _, _| drop_line(s, from.ix, ix, accent))
                .on_drop(cx.listener(move |shell, from: &DraggedHost, _, cx| {
                    shell.move_host(from.ix, &Spot::At(ix), cx);
                }))
        })
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |shell, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some((at, host)) = shell.host_named(&right_click_name, cx) {
                    shell.open_host_menu(&host, at, e.position, cx);
                }
            }),
        )
        .child(status_slot(ix, status, filled, t))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(prod_mark::GAP))
                .child(
                    // Glyphs wider than the estimate end in an ellipsis, never a silent clip.
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(NAME_SIZE))
                        .line_height(px(17.))
                        .text_color(colors::row_name(t, active, filled))
                        .child(name),
                )
                .when(host.prod, |el| el.child(prod_mark::mark(t))),
        )
        // The meta is only drawn whole: `fit_meta` already dropped what would not fit, so the
        // name is what is shortened, never an address cut mid-octet.
        .when_some(host_row.address.clone(), |el, text| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(meta_size))
                    .text_color(colors::row_address(t, filled))
                    .child(SharedString::from(text)),
            )
        })
        .when_some(host_row.tip.clone(), |el, tip| el.hint(tip, t))
}

/// zeron's footer: a pill on the left (here: sync) and the settings gear on the right.
fn footer(pill: &SyncPill, t: &Theme, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    // The pill takes its hover fill under the pointer: its word and icon hold at rest and there.
    let sync_hover = Surface::on(Ground::Window, Fill::SyncHover);
    div()
        .px(px(8.))
        .py(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.))
        .child(
            div()
                .id("footer-sync")
                .role(Role::Button)
                .aria_label(pill.tip.clone())
                .hint(pill.tip.clone(), t)
                .h(px(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.text_on_hover(Text::SyncWord, Surface::WINDOW, sync_hover))
                .hover_fade(
                    "footer-sync",
                    gpui::transparent_black(),
                    t.layer(Fill::SyncHover),
                )
                .on_click(cx.listener(|s, _, w, cx| s.open_settings_at_sync(w, cx)))
                .child(icon(icons::CLOUD).size(px(16.)).text_color(t.mark_on_hover(
                    Mark::Icon,
                    Surface::WINDOW,
                    sync_hover,
                )))
                .child("Sync")
                .when_some(pill.dot, |el, dot| {
                    el.child(status_dot::draw(
                        "footer-sync-dot",
                        dot,
                        status_dot::SIZE,
                        dot.color_on_hover(t, Surface::WINDOW, sync_hover),
                    ))
                }),
        )
        .child(
            icon_button("footer-settings", icons::SETTINGS, 28., 15., t)
                .command_button(ShortcutId::Settings, t)
                .on_click(cx.listener(|s, _, w, cx| s.toggle_settings(w, cx))),
        )
}

pub fn icon_button(
    id: impl Into<gpui::ElementId>,
    path: &'static str,
    box_size: f32,
    icon_size: f32,
    t: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let id = id.into();
    let key = format!("icon-button-{id}");
    div()
        .id(id)
        .flex_none()
        .size(px(box_size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .hover_fade(key, gpui::transparent_black(), t.layer(Fill::Control))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            icon(path)
                .size(px(crate::theme::fit(box_size, icon_size)))
                .text_color(t.mark_on(Mark::Icon, Surface::on(Ground::Window, Fill::Control))),
        )
}

#[path = "sidebar_a11y.rs"]
mod a11y;
#[path = "sidebar_colors.rs"]
mod colors;
#[path = "sidebar_drag.rs"]
mod drag;

#[cfg(test)]
#[path = "fill_layer_tests.rs"]
mod fill_layer_tests;
#[cfg(test)]
#[path = "sidebar_prod_tests.rs"]
mod prod_tests;
#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
