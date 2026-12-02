// Adapted from zeron crates/ui/src/shell.rs (JumpSession slot action, titlebar group rhythm) (MIT).
//! Session tabs in the titlebar strip and the shortcuts that move between them.

use crate::hover::Accessible as _;
use crate::hover::HoverFade as _;
use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    Action, AnyElement, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, KeyBinding, MouseButton, ParentElement, Pixels, Render, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, actions, div, px,
};

use crate::files_panel_clip::DraggedRows;
use crate::host_description::{said, shorten};
use crate::icons::{self, icon};
use crate::indicator::Dot;
use crate::prod_mark;
use crate::shell::Shell;
use crate::status_dot;
use crate::tab_set::Heading;
use crate::text_input::TextInput;
use crate::theme::surface::{Fill, Ground, Wash};
use crate::theme::{CONTROL_RADIUS, Mark, Surface, Text, Theme};

actions!(tern, [CloseTab, NextTab, PrevTab]);

/// Activate the tab at a zero-based slot: one action carrying the slot, as zeron's
/// `JumpSession`, rather than nine near-identical actions.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = tern, no_json)]
pub struct ActivateTab(pub usize);

/// Focus the front tab's pane numbered `n` (1–9) in reading order: ⌥⌘ and the digit.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = tern, no_json)]
pub struct FocusPaneNumber(pub usize);

pub fn bindings() -> Vec<KeyBinding> {
    // ⌘W and ⌘⇧[ / ⌘⇧] are in the keymap; these second chords and the slots stay fixed.
    let mut b = vec![
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PrevTab, None),
    ];
    for slot in 0..9 {
        b.push(KeyBinding::new(
            &crate::keymap::tab_slot(slot + 1),
            ActivateTab(slot),
            None,
        ));
        b.push(KeyBinding::new(
            &crate::keymap::pane_slot(slot + 1),
            FocusPaneNumber(slot + 1),
            None,
        ));
    }
    b
}

/// What the strip needs to know about one tab.
pub struct TabInfo {
    /// What the tab is called and how many other panes it holds.
    pub heading: Heading,
    /// The focused pane's Host is prod: the `PROD` mark follows the title.
    pub prod: bool,
    /// The session's output is being written to a file.
    pub logging: bool,
    /// Typing here, or receiving what is typed in another tab.
    pub broadcast: bool,
    /// One per pane, in the tab's pane order: a dropped pane's is red even in a background
    /// tab.
    pub dots: Vec<Dot>,
    /// Which of `dots` is the focused pane's.
    pub front: usize,
    /// One pane fills the tab for now; the split comes back with ⇧⌘↩.
    pub zoomed: bool,
    /// The field that is editing this tab's title right now.
    pub rename: Option<Entity<TextInput>>,
}

impl TabInfo {
    pub fn label(&self) -> &str {
        &self.heading.text
    }

    /// The title as the strip draws it: cut once in the middle. A prod Tab keeps as many
    /// characters; on a crowded strip the title's own box gives way before the mark does.
    pub fn title(&self) -> String {
        shorten(self.label(), TITLE_CHARS)
    }

    /// The focused pane's dot.
    pub fn dot(&self) -> Dot {
        self.dots.get(self.front).copied().unwrap_or(Dot::Idle)
    }
}

/// The narrowest a tab gets: dots, a few characters of title and the close mark.
const MIN_WIDTH: f32 = 72.;
/// The widest a tab gets: room for the 18 characters a title keeps.
const MAX_WIDTH: f32 = 200.;
/// How many characters a title keeps before the middle is cut.
pub(crate) const TITLE_CHARS: usize = 18;

/// A tab's dots from its panes, in order; a pane with no session (a Files tab) is idle.
pub fn tab_dots(panes: impl IntoIterator<Item = Option<Dot>>) -> Vec<Dot> {
    panes
        .into_iter()
        .map(|dot| dot.unwrap_or(Dot::Idle))
        .collect()
}

/// What a tab drag carries: the slot it started from and what to draw under the pointer.
#[derive(Clone)]
pub struct DraggedTab {
    pub ix: usize,
    label: SharedString,
    background: Hsla,
    color: Hsla,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(26.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(CONTROL_RADIUS))
            .bg(self.background)
            .text_color(self.color)
            .text_sm()
            .shadow_md()
            .child(self.label.clone())
    }
}

/// The strip's scroll position, and the tab it still owes the user a view of.
#[derive(Clone, Default)]
pub struct StripScroll {
    handle: ScrollHandle,
    /// The tab to bring into view and how many more tries it gets.
    pending: Rc<Cell<Option<(usize, u8)>>>,
    /// The tab in front, and the strip's width when it was last drawn: a strip that changed
    /// size, with the window or the tab count, owes that tab a view again.
    front: Rc<Cell<usize>>,
    width: Rc<Cell<Pixels>>,
}

impl StripScroll {
    /// Scrolls the least that shows tab `ix` whole, on the next frame.
    pub fn reveal(&self, ix: usize) {
        self.handle.scroll_to_item(ix);
        self.pending.set(Some((ix, 3)));
    }

    /// Whether the tabs are wider than the strip, as of the last frame drawn.
    fn overflows(&self) -> bool {
        self.handle.max_offset().x > px(0.)
    }

    /// Checks a requested reveal against the frame just painted; true when it needs another.
    /// gpui places the tab by the strip's size in the frame before, which is wrong on the
    /// first frame and whenever the strip changed size at the same time.
    fn check_reveal(&self) -> bool {
        let width = self.handle.bounds().size.width;
        if self.width.replace(width) != width && self.pending.get().is_none() {
            self.pending.set(Some((self.front.get(), 3)));
        }
        let Some((ix, tries)) = self.pending.take() else {
            return false;
        };
        let Some(mut tab) = self.handle.bounds_for_item(ix) else {
            return false;
        };
        tab.origin += self.handle.offset();
        let strip = self.handle.bounds();
        if tries == 0 || (tab.left() >= strip.left() && tab.right() <= strip.right()) {
            return false;
        }
        self.handle.scroll_to_item(ix);
        self.pending.set(Some((ix, tries - 1)));
        true
    }
}

/// Tabs shrink like a browser's (200 wide down to 72) and the strip scrolls sideways once
/// they no longer fit; `scroll` keeps the active one in view. Then a button at the end lists
/// every tab, since a tab scrolled out of sight is otherwise only a guess away.
pub fn strip(
    tabs: &[TabInfo],
    active: usize,
    scroll: &StripScroll,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let pills = tabs
        .iter()
        .enumerate()
        .map(|(ix, tab)| tab_pill(ix, tab, ix == active, t, cx).into_any_element())
        .collect();
    let menu = scroll.overflows().then(|| {
        crate::chrome::control("tab-overflow", t)
            .icon_button("Show all tabs", t)
            .on_click(cx.listener(|shell, e: &gpui::ClickEvent, _, cx| {
                shell.open_tabs_menu(e.position(), cx)
            }))
            .child(
                icon(icons::CHEVRON_RIGHT)
                    .size(px(16.))
                    .text_color(t.mark_on(Mark::Icon, Surface::WINDOW))
                    .with_transformation(gpui::Transformation::rotate(gpui::radians(
                        std::f32::consts::FRAC_PI_2,
                    ))),
            )
            .into_any_element()
    });
    frame(pills, menu, scroll, active)
}

/// The scrolling row, then a slot for the overflow button. The slot is always there, so the
/// button appearing moves nothing: the row keeps its width, and the active tab stays where
/// `reveal` put it. gpui measures overflow while drawing, after the button was chosen, so a
/// probe asks for one more frame when the button should have appeared or gone.
fn frame(
    pills: Vec<AnyElement>,
    menu: Option<AnyElement>,
    scroll: &StripScroll,
    active: usize,
) -> impl IntoElement + use<> {
    scroll.front.set(active);
    let shown = menu.is_some();
    let probed = scroll.clone();
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .min_w_0()
        .flex_shrink(1.)
        .child(
            div()
                .id("tab-strip")
                .role(Role::TabList)
                .aria_label("Sessions")
                .flex()
                .items_center()
                .gap(px(2.))
                .min_w_0()
                .flex_shrink(1.)
                .overflow_x_scroll()
                .track_scroll(&scroll.handle)
                .children(pills),
        )
        .child(div().flex_none().size(px(24.)).children(menu))
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    // A notify now would be dropped: the window is mid-draw.
                    if probed.overflows() != shown || probed.check_reveal() {
                        window.request_animation_frame();
                    }
                },
            )
            .absolute()
            .size_0(),
        )
}

/// A tab's size and inner layout, apart from what it shows and does.
fn pill_box(ix: usize) -> gpui::Stateful<gpui::Div> {
    div()
        .id(("tab", ix))
        .group("tab")
        .h(px(26.))
        .flex_shrink(1.)
        .min_w(px(MIN_WIDTH))
        .max_w(px(MAX_WIDTH))
        .pl(px(10.))
        .pr(px(4.))
        .flex()
        .items_center()
        .gap(px(6.))
}

/// A tab pill while its title is being edited: holds `MAX_WIDTH` so the inline `TextInput`
/// (which has no intrinsic width of its own) never collapses to a sliver on a short or split tab.
fn renaming_pill_box(ix: usize) -> gpui::Stateful<gpui::Div> {
    pill_box(ix).flex_none().w(px(MAX_WIDTH)).pr(px(6.))
}

/// The inline title field inside a renaming tab: accent outline on the tab's own surface, so
/// text and placeholder keep `Surface::TAB_FIELD` / `Surface::WINDOW` contrast without a fill.
fn rename_box(t: &Theme) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .h(px(22.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .border_1()
        .border_color(t.accent)
        .overflow_hidden()
}

fn tab_pill(
    ix: usize,
    tab: &TabInfo,
    active: bool,
    t: &Theme,
    cx: &mut Context<Shell>,
) -> impl IntoElement + use<> {
    let tab_surface = Surface::on(
        Ground::Window,
        if active { Fill::Active } else { Fill::Hover },
    );
    let popup = Surface::on(Ground::Popup, Fill::None);
    let dragged = DraggedTab {
        ix,
        label: SharedString::from(tab.title()),
        background: t.fill(popup),
        color: t.text_on(Text::Main, popup),
    };
    // A Tab a dragged Tab or row would land on: muted cannot hold on the accent there, so its
    // words and its close mark are main.
    let drop_fill = t.layer(Fill::DropTarget);
    let on_drop = t.text_on(Text::Main, Surface::on(Ground::Window, Fill::DropTarget));
    let renaming = tab.rename.clone();
    let is_renaming = renaming.is_some();
    // The close button lays the hover fill over the Tab's under its own pointer.
    let close_under = Surface::on(
        Ground::Window,
        if active {
            Fill::HoverOnActive
        } else {
            Fill::DoubleHover
        },
    );
    let close_hover = t.text_on(Text::Main, close_under);
    let pill = if is_renaming {
        renaming_pill_box(ix)
    } else {
        pill_box(ix)
    };
    pill.role(Role::Tab)
        .aria_label(tab_label(tab))
        .aria_selected(active)
        .rounded(px(CONTROL_RADIUS))
        .when(!is_renaming, |el| el.cursor_pointer())
        .text_sm()
        // The mark is never cut, so a prod tab has its room on top of a Tab's, at the
        // narrowest and at the widest.
        .when(!is_renaming && tab.prod, |el| {
            el.min_w(px(MIN_WIDTH + prod_mark::room()))
                .max_w(px(MAX_WIDTH + prod_mark::room()))
        })
        .when(active, |el| {
            el.bg(t.layer(Fill::Active))
                .text_color(t.text_on(Text::Main, tab_surface))
        })
        .when(!active, |el| {
            el.text_color(t.text_on_hover(Text::Muted, Surface::WINDOW, tab_surface))
                .hover_fade(
                    format!("tab-{ix}"),
                    gpui::transparent_black(),
                    t.layer(Fill::Hover),
                )
        })
        // A click on a tab must not also start a window drag from the titlebar.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |shell, e: &gpui::ClickEvent, window, cx| {
            // A click inside the title field is for the field, not for the tab.
            if shell.is_renaming(ix) {
                return;
            }
            if e.click_count() >= 2 {
                shell.start_rename(ix, window, cx);
            } else {
                shell.show_tab(ix, window, cx);
            }
        }))
        // While renaming, leave mouse drags to the text field for selection.
        .when(!is_renaming, |el| {
            el.on_drag(dragged, |tab, _, _, cx| cx.new(|_| tab.clone()))
        })
        .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(drop_fill).text_color(on_drop))
        .on_drop(cx.listener(move |shell, from: &DraggedTab, window, cx| {
            shell.move_tab(from.ix, ix, window, cx)
        }))
        // Files panel rows dropped on a tab go to the pane focused in it.
        .drag_over::<DraggedRows>(move |style, _, _, _| style.bg(drop_fill).text_color(on_drop))
        .on_drop(cx.listener(move |shell, rows: &DraggedRows, window, cx| {
            shell.drop_rows_on_tab(ix, rows, window, cx)
        }))
        .when(!is_renaming, |el| {
            el.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |shell, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    shell.open_tab_menu(ix, e.position, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |shell, _, window, cx| shell.close_tab_at(ix, window, cx)),
            )
        })
        .child(pane_dots(ix, &tab.dots, active, t))
        .child(match renaming {
            Some(input) => rename_box(t)
                .child(input)
                .on_mouse_down_out(cx.listener(|shell, _, window, cx| {
                    shell.commit_rename(window, cx);
                }))
                .into_any_element(),
            None => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(active, |el| el.font_weight(FontWeight::MEDIUM))
                .child(SharedString::from(tab.title()))
                .into_any_element(),
        })
        // After the title, which has already given up the room; never cut by the layout.
        .when(!is_renaming && tab.prod, |el| el.child(prod_mark::mark(t)))
        .when(!is_renaming && tab.heading.others > 0, |el| {
            el.child(badge(format!("+{}", tab.heading.others).into(), active, t))
        })
        // The tab's other panes are still there, out of sight.
        .when(!is_renaming && tab.zoomed, |el| {
            el.child(badge("zoomed".into(), active, t))
        })
        .when(!is_renaming && tab.broadcast, |el| {
            el.child(state_badge("BCAST", Wash::Broadcast, tab_surface, t))
        })
        .when(!is_renaming && tab.logging, |el| {
            el.child(state_badge("LOG", Wash::Log, tab_surface, t))
        })
        .when(!is_renaming, |el| {
            el.child(
                div()
                    .id(("close", ix))
                    // Not a command button: this closes the whole Tab, ⌘W closes one Pane of a split.
                    .icon_button("Close tab", t)
                    .size(px(20.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .text_color(t.mark_on(Mark::Faint, tab_surface))
                    .invisible()
                    .group_hover("tab", |s| s.visible())
                    .when(active, |el| el.visible())
                    .hover_fade(
                        format!("tab-close-{ix}"),
                        gpui::transparent_black(),
                        t.layer(close_under.fill),
                    )
                    .hover(move |s| s.text_color(close_hover))
                    .group_drag_over::<DraggedTab>("tab", move |s| s.text_color(on_drop))
                    .group_drag_over::<DraggedRows>("tab", move |s| s.text_color(on_drop))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.close_tab_at(ix, window, cx);
                    }))
                    .child("×"),
            )
        })
}

/// A Tab's state word (BCAST, LOG) on its wash over the Tab's surface `on`.
fn state_badge(word: &'static str, wash: Wash, on: Surface, t: &Theme) -> impl IntoElement {
    let washed = Surface {
        wash: Some(wash),
        ..on
    };
    div()
        .flex_none()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(3.))
        .bg(t.wash(wash))
        .text_color(t.text_on(Text::Main, washed))
        .text_size(px(10.))
        .child(word)
}

/// How a dot is said aloud; a host that is not connected has nothing to add.
pub fn status_words(dot: Dot) -> Option<&'static str> {
    (dot != Dot::Idle).then(|| dot.label())
}

/// A tab as VoiceOver reads it: the title, then what the badges and the dot show.
fn tab_label(tab: &TabInfo) -> String {
    let dropped = tab
        .dots
        .iter()
        .enumerate()
        .filter(|(n, d)| *n != tab.front && **d == Dot::Closed)
        .count();
    let also = if tab.dot() == Dot::Closed {
        " more"
    } else {
        ""
    };
    let dropped_others = match dropped {
        0 => String::new(),
        1 => format!("1{also} pane disconnected"),
        n => format!("{n}{also} panes disconnected"),
    };
    let mut label = said(tab.label(), tab.prod);
    let more = format!("{} more panes", tab.heading.others);
    for (on, words) in [
        (tab.heading.others > 0, more.as_str()),
        (tab.zoomed, "zoomed"),
        (tab.broadcast, "broadcasting"),
        (tab.logging, "logging"),
        (true, status_words(tab.dot()).unwrap_or_default()),
        (!dropped_others.is_empty(), dropped_others.as_str()),
    ] {
        if on && !words.is_empty() {
            label.push_str(", ");
            label.push_str(words);
        }
    }
    label
}

/// What a Tab's badge is drawn on: at rest, under the pointer, and under a drag that would land
/// on its Tab, where the badge's active fill lies on the drop target.
fn badge_surfaces(active: bool) -> [Surface; 3] {
    let on = |fill| Surface::on(Ground::Window, fill);
    if active {
        [on(Fill::Badge), on(Fill::Badge), on(Fill::DropBadge)]
    } else {
        [on(Fill::Active), on(Fill::HoverBadge), on(Fill::DropBadge)]
    }
}

/// A badge's words on each of [`badge_surfaces`]: main, but muted on an inactive Tab at rest.
/// Muted cannot hold on the drop target, so a drag over the Tab makes them main, as it does
/// the Tab's words and its close mark.
fn badge_colors(active: bool, t: &Theme) -> [Hsla; 3] {
    let [rest, pointed, dropped] = badge_surfaces(active);
    let resting = if active { Text::Main } else { Text::Muted };
    [
        t.text_on(resting, rest),
        t.text_on(Text::Main, pointed),
        t.text_on(Text::Main, dropped),
    ]
}

/// A small note on a tab's pill: how many more panes it holds, or that one is zoomed.
fn badge(text: SharedString, active: bool, t: &Theme) -> impl IntoElement + use<> {
    let [color, hover_text, on_drop] = badge_colors(active, t);
    div()
        .flex_none()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(3.))
        .bg(t.layer(Fill::Active))
        .text_color(color)
        .when(!active, |el| {
            el.group_hover("tab", move |s| s.text_color(hover_text))
        })
        .group_drag_over::<DraggedTab>("tab", move |s| s.text_color(on_drop))
        .group_drag_over::<DraggedRows>("tab", move |s| s.text_color(on_drop))
        .text_size(px(10.))
        .child(text)
}

/// The tab's dots side by side, half a dot apart: on the active fill, or on the window colour
/// and the hover fill under the pointer; a drag that would land on the Tab lays the drop
/// target under them.
fn pane_dots(ix: usize, dots: &[Dot], active: bool, t: &Theme) -> impl IntoElement + use<> {
    let on = |fill| Surface::on(Ground::Window, fill);
    let drop = on(Fill::DropTarget);
    let t = *t;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(status_dot::SIZE / 2.0))
        .children(dots.iter().enumerate().map(move |(n, &dot)| {
            let color = if active {
                dot.color(&t, on(Fill::Active))
            } else {
                dot.color_on_hover(&t, Surface::WINDOW, on(Fill::Hover))
            };
            let on_drop = dot.color(&t, drop);
            let disc = status_dot::disc(dot, status_dot::SIZE, color)
                .group_drag_over::<DraggedTab>("tab", move |s| status_dot::paint(s, dot, on_drop))
                .group_drag_over::<DraggedRows>("tab", move |s| status_dot::paint(s, dot, on_drop));
            status_dot::breathe(SharedString::from(format!("tab-dot-{ix}-{n}")), dot, disc)
        }))
}

/// Moves the tab at `from` so it ends up at `to`, and returns where the active tab is now, so
/// the one in front stays in front whichever tab was dragged.
pub fn reorder<T>(items: &mut Vec<T>, active: usize, from: usize, to: usize) -> usize {
    if from >= items.len() || to >= items.len() || from == to {
        return active;
    }
    let item = items.remove(from);
    items.insert(to, item);
    if active == from {
        to
    } else if from < active && to >= active {
        active - 1
    } else if from > active && to <= active {
        active + 1
    } else {
        active
    }
}

/// The slot after `active` when moving by `delta`, wrapping at both ends.
pub fn step(active: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    (active as isize + delta).rem_euclid(len as isize) as usize
}

#[cfg(test)]
#[path = "tab_strip_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod layout_tests;
