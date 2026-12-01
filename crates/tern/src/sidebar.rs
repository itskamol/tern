// Adapted from zeron crates/ui/src/shell.rs (render_chat_row, sidebar footer) and
// crates/ui/src/shell/sidebar_sections.rs + spaces.rs (section header, project header) (MIT).
//! The host list, laid out as zeron's sidebar: a header with +, collapsible sections (tern's
//! own connections, then `~/.ssh/config`), one-line rows, and a footer with sync and settings.
//! Every row action lives in the right-click menu; hover shows a "…" that opens the same menu.

use crate::theme::surface::{Fill as SurfaceFill, Ground, Surface, Text};

use crate::hover::Accessible as _;
use crate::hover::HoverFade as _;
use gpui::prelude::FluentBuilder;
use gpui::{
    AppContext as _, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Transformation, div,
    percentage, px,
};

use crate::chrome_list::{ChromeList, Fill, HostRow, SyncPill};
use crate::connections::{Connection, Spot};
use crate::host_description::{HostDescription, shorten};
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
    let d = HostDescription::saved(connection, None);
    format!(
        "{} {} {} {}",
        d.name,
        d.address,
        d.group.as_deref().unwrap_or_default(),
        d.tags.join(" ")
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
            body = body.child(row("found", item, meta_size, t, cx));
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
            body = body.child(row("host", item, meta_size, t, cx));
        }
        list = list.child(body);
        for (n, group) in sidebar.groups.iter().enumerate() {
            let toggled = group.name.clone();
            let into = Spot::EndOf(Some(group.name.clone()));
            let drop_fill = t.layer(SurfaceFill::DropTarget);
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
                    body = body.child(row("host", item, meta_size, t, cx));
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
                .bg(t.layer(SurfaceFill::Accent))
                .text_color(t.text_on(
                    Text::OnAccent,
                    Surface::on(Ground::Window, SurfaceFill::Accent),
                ))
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
                .hover_fade("import-ssh-config", t.row_hover, t.row_active)
                .text_color(t.text_on(Text::Main, Surface::on(Ground::Window, SurfaceFill::Hover)))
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
            .bg(t.ink(0.04))
            .text_size(px(13.))
            .on_key_down(cx.listener(Shell::on_search_key))
            .child(
                icon(icons::SEARCH)
                    .size(px(13.))
                    .text_color(t.text_on(Text::Icon, Surface::SEARCH_FIELD)),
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
                .command_button(crate::commands::ShortcutId::NewConnection, t)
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
    let on_drop = t.text_on(
        Text::Main,
        Surface::on(Ground::Window, SurfaceFill::DropTarget),
    );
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
fn status_slot(ix: usize, status: Option<Dot>, t: &Theme) -> impl IntoElement + use<> {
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
                t,
            ))
        })
}

/// One host on one line: dot, name, the address at the end. As in Finder's and Mail's
/// sidebars (HIG: Sidebars) pointing at a row changes nothing; only the active or keyboard-
/// selected host is filled, and its actions are in the menu a secondary click opens.
fn row(
    scope: &'static str,
    lit: &HostRow,
    meta_size: f32,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let ix = lit.ix;
    let host = &lit.host;
    let status = host.state;
    let active = lit.fill == Fill::Keyboard;
    let top = lit.fill == Fill::Selected;
    let filled = active || top;
    let name = SharedString::from(lit.name.clone());
    let dragged = DraggedHost {
        ix,
        label: SharedString::from(shorten(&host.name, 26)),
        background: t.popup,
        color: t.text_on(Text::Main, Surface::POPUP),
    };
    let accent = t.accent;
    div()
        .id((scope, ix))
        .role(Role::Button)
        .aria_label(a11y::host_label(host))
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
            let Some(host) = shell.hosts(cx).get(ix).cloned() else {
                return;
            };
            if e.modifiers().control {
                shell.open_host_menu(&host, ix, e.position(), cx);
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
                if let Some(host) = shell.hosts(cx).get(ix).cloned() {
                    shell.open_host_menu(&host, ix, e.position, cx);
                }
            }),
        )
        .child(status_slot(ix, status, t))
        // The name, and a prod Host's mark straight after it.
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
        .when_some(lit.address.clone(), |el, text| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(meta_size))
                    .text_color(colors::row_address(t, filled))
                    .child(SharedString::from(text)),
            )
        })
        .when_some(lit.tip.clone(), |el, tip| el.hint(tip, t))
}

/// zeron's footer: a pill on the left (here: sync) and the settings gear on the right.
fn footer(pill: &SyncPill, t: &Theme, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    // The pill takes its hover fill under the pointer; its word and icon are asked there.
    let sync_hover = Surface::on(Ground::Window, SurfaceFill::SyncHover);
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
                .text_color(t.text_on(Text::SyncWord, sync_hover))
                .hover_fade(
                    "footer-sync",
                    gpui::transparent_black(),
                    t.layer(SurfaceFill::SyncHover),
                )
                .on_click(cx.listener(|s, _, w, cx| s.open_settings_at_sync(w, cx)))
                .child(
                    icon(icons::CLOUD)
                        .size(px(16.))
                        .text_color(t.text_on(Text::Icon, sync_hover)),
                )
                .child("Sync")
                .when_some(pill.dot, |el, dot| {
                    el.child(status_dot::draw(
                        "footer-sync-dot",
                        dot,
                        status_dot::SIZE,
                        t,
                    ))
                }),
        )
        .child(
            icon_button("footer-settings", icons::SETTINGS, 28., 15., t)
                .command_button(crate::commands::ShortcutId::Settings, t)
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
        .hover_fade(
            key,
            gpui::transparent_black(),
            t.layer(SurfaceFill::Control),
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            icon(path)
                .size(px(crate::theme::fit(box_size, icon_size)))
                .text_color(t.text_on(
                    Text::Icon,
                    Surface::on(Ground::Window, SurfaceFill::Control),
                )),
        )
}

/// Layout numbers shared by drawing and [`row_inner_width`] so the width budget matches the row.
const LIST_PAD_X: f32 = 8.;
const GROUP_INDENT: f32 = 12.;
const ROW_PAD_X: f32 = 8.;
const DOT_SLOT: f32 = 13.;
const ROW_GAP: f32 = 8.;

/// Trailing address text size for the current display density.
pub fn meta_size(low_dpi: bool) -> f32 {
    if low_dpi { 12. } else { 11. }
}

/// What a row has to lay out: the sidebar less list padding, optional group indent, row padding,
/// the status dot slot and the two gaps around the name.
pub fn row_inner_width(sidebar_width: f32, grouped: bool) -> f32 {
    let indent = if grouped { GROUP_INDENT } else { 0. };
    (sidebar_width - 2. * LIST_PAD_X - indent - 2. * ROW_PAD_X - DOT_SLOT - 2. * ROW_GAP).max(0.)
}

/// The widest the trailing meta may be, as a share of the row's inner width.
const META_SHARE: f32 = 0.55;

/// The meta that fits in a row `inner` px wide at `size` px text: the address, else the host
/// without its port, else nothing. An address is never cut, so an IP never loses an octet; the
/// full text stays in the row's hover tip. Digits in Geist run about 0.6 em.
pub fn fit_meta(host: &HostDescription, inner: f32, size: f32) -> Option<String> {
    let budget = inner * META_SHARE;
    let fits = |s: &str| s.chars().count() as f32 * size * 0.6 <= budget;
    let full = &host.short_address;
    if full.is_empty() {
        return None;
    }
    if fits(full) {
        return Some(full.clone());
    }
    (host.host != host.name && fits(&host.host)).then(|| host.host.clone())
}

/// The row name's text size.
const NAME_SIZE: f32 = 13.;

/// A row's name, shortened once in the middle to what the row has left beside `meta`, and to
/// 26 at most, so the row never cuts it again at its end. Measured as `fit_meta` measures.
pub fn fit_name(name: &str, inner: f32, meta: Option<&str>, meta_size: f32) -> String {
    let beside = meta.map_or(0., |m| m.chars().count() as f32 * meta_size * 0.6);
    let room = ((inner - beside) / (NAME_SIZE * 0.6)).max(0.) as usize;
    shorten(name, room.min(26))
}

/// The row's hover tip: the full address, whenever the row does not show its address whole.
pub fn tip<'a>(host: &'a HostDescription, meta: Option<&str>) -> Option<&'a str> {
    (meta != Some(host.short_address.as_str())).then_some(host.address.as_str())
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
