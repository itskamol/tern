// Adapted from zeron crates/ui/src/popover.rs (popover_card, menu_row, menu_separator) (MIT).
//! The right-click menu for host rows and tabs: every action on a host in one place, opened
//! at the pointer. A click outside, Escape or choosing an item closes it.

use crate::hover::HoverFade as _;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    SharedString, StatefulInteractiveElement, Styled, Window, anchored, deferred, div, px,
};
use tern_ssh::{ConnectSpec, HostEntry};

use super::{Shell, ThemeTarget};
use crate::commands::ShortcutId;
use crate::icons::{self, icon};
use crate::keymap::{Keymap, badge};
use crate::tab_set::Paned as _;
use crate::theme::surface::{Fill, Ground, Mark, Status};
use crate::theme::{Surface, Text, Theme};

type Run = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;

enum Item {
    Action {
        icon: &'static str,
        label: SharedString,
        destructive: bool,
        command: Option<ShortcutId>,
        run: Run,
    },
    Separator,
}

impl Item {
    fn with_command(mut self, id: ShortcutId) -> Self {
        if let Self::Action { command, .. } = &mut self {
            *command = Some(id);
        }
        self
    }

    /// The chip only when `shown`: a chord acts on the Active tab, so only that Tab's menu names it.
    fn with_command_when(self, shown: bool, id: ShortcutId) -> Self {
        if shown { self.with_command(id) } else { self }
    }
}

fn action(
    icon: &'static str,
    label: impl Into<SharedString>,
    run: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> Item {
    Item::Action {
        icon,
        label: label.into(),
        destructive: false,
        command: None,
        run: Rc::new(run),
    }
}

fn destructive(
    icon: &'static str,
    label: impl Into<SharedString>,
    run: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> Item {
    Item::Action {
        icon,
        label: label.into(),
        destructive: true,
        command: None,
        run: Rc::new(run),
    }
}

pub(super) struct ContextMenu {
    position: Point<Pixels>,
    items: Vec<Item>,
}

impl Shell {
    fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        items: Vec<Item>,
        cx: &mut Context<Self>,
    ) {
        if !self.open_overlay(crate::main_area::Overlay::ContextMenu, cx) {
            return;
        }
        self.context_menu = Some(ContextMenu { position, items });
        cx.notify();
    }

    /// Right-click on a host row; `editable` is its index among tern's connections.
    pub(crate) fn open_host_menu(
        &mut self,
        host: &HostEntry,
        editable: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let alias = host.alias.clone();
        let connect = host.clone();
        let mut items = vec![action(icons::TERMINAL, "Connect", move |s, w, cx| {
            s.connect_host(&connect, w, cx)
        })];
        let fresh = host.clone();
        items.push(action(icons::PLUS, "Open in new tab", move |s, w, cx| {
            s.open_new_tab(&fresh, w, cx)
        }));
        items.push(Item::Separator);
        items.push(action(icons::PEN, "Edit…", move |s, w, cx| {
            let draft = s.connection(editable, cx);
            s.open_form(Some(editable), draft, w, cx);
        }));
        let theme_alias = alias.clone();
        items.push(action(icons::PALETTE, "Theme…", move |s, w, cx| {
            s.open_theme_picker(ThemeTarget::Host(theme_alias.clone()), w, cx)
        }));
        items.push(Item::Separator);
        // The menu is already a deliberate second step, so remove at once; Undo covers it.
        items.push(destructive(icons::TRASH, "Remove", move |s, _, cx| {
            s.confirm_delete = Some(editable);
            s.delete_connection(editable, cx);
        }));
        self.open_context_menu(position, items, cx);
    }

    /// Right-click on a tab.
    pub(crate) fn open_tab_menu(
        &mut self,
        ix: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(ix) else {
            return;
        };
        // The Focused pane's Host: what "New tab to this host" and "Theme…" act on.
        let host = tab.front().host().to_owned();
        // A chord acts on the Active tab: a row names it in that Tab's menu only.
        let active = ix == self.tabs.active();
        let rename = move || {
            action(icons::PEN, "Rename…", move |s, w, cx| {
                s.start_rename(ix, w, cx)
            })
            .with_command_when(active, ShortcutId::RenameTab)
        };
        let Some(session) = tab.session() else {
            // A Files tab has nothing of a session's to offer: a name, and closing.
            // No chord on "Close tab": the row closes the whole Tab, ⌘W closes one Pane of a
            // split.
            let items = vec![
                rename(),
                destructive(icons::CLOSE, "Close tab", move |s, w, cx| {
                    s.close_tab_at(ix, w, cx)
                }),
            ];
            self.open_context_menu(position, items, cx);
            return;
        };
        let closed = session.read(cx).status().is_dormant();
        let logging = session.read(cx).is_logging();
        let broadcasting = self.is_broadcasting(tab.id);
        let mut items = Vec::new();
        if closed {
            items.push(action(icons::RESTART, "Reconnect", move |s, w, cx| {
                if let Some(session) = s.tabs.get(ix).and_then(|t| t.session().cloned()) {
                    session.update(cx, |s, cx| s.reconnect(cx));
                }
                s.show_tab(ix, w, cx);
            }));
        }
        let again = host.clone();
        items.push(action(
            icons::PLUS,
            "New tab to this host",
            move |s, w, cx| match s.hosts(cx).iter().find(|h| h.alias == again).cloned() {
                Some(host) => s.open_new_tab(&host, w, cx),
                None => s.connect_target(&again, w, cx),
            },
        ));
        items.push(rename());
        if broadcasting {
            items.push(
                action(icons::CLOSE, "Stop broadcasting", |s, _, cx| {
                    s.stop_broadcast(cx)
                })
                .with_command_when(active, ShortcutId::BroadcastInput),
            );
        }
        items.push(
            action(icons::KEYBOARD, "Broadcast input to…", move |s, _, cx| {
                s.open_broadcast_picker(ix, position, cx)
            })
            .with_command_when(active, ShortcutId::BroadcastInput),
        );
        if logging {
            items.push(
                action(icons::INFO, "Stop logging", move |s, _, cx| {
                    s.stop_logging(ix, cx)
                })
                .with_command_when(active, ShortcutId::SessionLogging),
            );
        } else {
            items.push(
                action(icons::INFO, "Start logging…", move |s, _, cx| {
                    s.start_logging(ix, cx)
                })
                .with_command_when(active, ShortcutId::SessionLogging),
            );
        }
        items.push(
            action(icons::FOLDER, "Open Files tab", move |s, w, cx| {
                s.open_files_tab(Some(ix), w, cx)
            })
            .with_command_when(active, ShortcutId::BrowseFiles),
        );
        items.push(
            action(icons::GLOBE, "Port forwards…", move |s, w, cx| {
                s.open_forwards_panel(ix, position, w, cx)
            })
            .with_command_when(active, ShortcutId::PortForwards),
        );
        let theme_alias = host;
        items.push(
            action(icons::PALETTE, "Theme…", move |s, w, cx| {
                s.open_theme_picker(ThemeTarget::Host(theme_alias.clone()), w, cx)
            })
            .with_command_when(active, ShortcutId::Theme),
        );
        items.push(Item::Separator);
        items.push(destructive(icons::CLOSE, "Close tab", move |s, w, cx| {
            s.close_tab_at(ix, w, cx)
        }));
        if self.tabs.len() > 1 {
            items.push(destructive(
                icons::CLOSE,
                "Close other tabs",
                move |s, w, cx| s.close_other_tabs(ix, w, cx),
            ));
        }
        self.open_context_menu(position, items, cx);
    }

    /// The button at the end of an overflowing tab strip: every tab by name, the one in front
    /// checked, so a tab scrolled out of sight is one click away.
    pub(crate) fn open_tabs_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let items = self
            .tabs
            .iter()
            .enumerate()
            .map(|(ix, tab)| {
                let heading = tab.heading();
                let name = crate::host_description::shorten(&heading.text, 40);
                let label = if ix == self.tabs.active() {
                    format!("{name}  ✓")
                } else {
                    name
                };
                action(icons::TERMINAL, label, move |s, w, cx| {
                    s.show_tab(ix, w, cx)
                })
            })
            .collect();
        self.open_context_menu(position, items, cx);
    }

    /// Right-click on an entry in Settings → Vault.
    pub(crate) fn open_vault_menu(
        &mut self,
        key: tern_vault::Key,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let mut items = Vec::new();
        if matches!(key, tern_vault::Key::SshKey { .. }) {
            let copy = key.clone();
            items.push(action(icons::COPY, "Copy public key", move |s, _, cx| {
                s.copy_public_key(&copy, cx)
            }));
            items.push(Item::Separator);
        }
        items.push(destructive(icons::TRASH, "Delete", move |s, _, cx| {
            s.delete_secret(&key, cx)
        }));
        self.open_context_menu(position, items, cx);
    }

    /// A second session to the same host, even when one is already open.
    fn open_new_tab(&mut self, host: &HostEntry, window: &mut Window, cx: &mut Context<Self>) {
        match ConnectSpec::from_host_entry(host) {
            Ok(spec) => self.open_tab(super::Launch::Ssh(spec), &host.alias, window, cx),
            Err(e) => self.alert_failed(e.to_string(), cx),
        }
    }

    fn close_other_tabs(&mut self, keep: usize, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.tabs.close_others(keep);
        if closed.is_empty() {
            return;
        }
        for tab in &closed {
            self.on_tab_closed(tab.id);
        }
        self.sync_broadcast(cx);
        self.front_tab_changed(window, cx);
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            self.close_overlay(crate::main_area::Overlay::ContextMenu);
            cx.notify();
        }
    }

    /// The labels of the open menu's actions, in order; separators left out.
    #[cfg(test)]
    pub(super) fn menu_labels(&self) -> Vec<String> {
        self.context_menu
            .as_ref()
            .map(|menu| {
                menu.items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Action { label, .. } => Some(label.to_string()),
                        Item::Separator => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The labels of the open menu's actions that carry a command's chip, in order.
    #[cfg(test)]
    pub(super) fn menu_chipped_labels(&self) -> Vec<String> {
        self.context_menu
            .as_ref()
            .map(|menu| {
                menu.items
                    .iter()
                    .filter_map(|item| match item {
                        Item::Action {
                            label,
                            command: Some(_),
                            ..
                        } => Some(label.to_string()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Closes the menu, then does what the chosen row does.
    fn run_menu_item(&mut self, run: &Run, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.close_overlay(crate::main_area::Overlay::ContextMenu);
        run(self, window, cx);
        cx.notify();
    }

    /// Chooses the open menu's row labelled `label`, as a click on it does; false when the menu
    /// has no such row.
    #[cfg(test)]
    pub(super) fn choose_menu_item(
        &mut self,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let run = self.context_menu.as_ref().and_then(|menu| {
            menu.items.iter().find_map(|item| match item {
                Item::Action { label: l, run, .. } if l.as_ref() == label => Some(run.clone()),
                _ => None,
            })
        });
        let found = run.is_some();
        if let Some(run) = run {
            self.run_menu_item(&run, window, cx);
        }
        found
    }

    pub(super) fn render_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.context_menu.as_ref()?;
        let t = self.theme;
        let popup = Surface::on(Ground::Popup, Fill::None);
        let colors = MenuRowColors::of(&t);
        let has_commands = menu.items.iter().any(|item| {
            matches!(
                item,
                Item::Action {
                    command: Some(_),
                    ..
                }
            )
        });
        let mut card = div()
            .id("context-menu")
            .occlude()
            .min_w(px(216.))
            .max_w(px(360.))
            .when(has_commands, |card| card.w(px(216.)))
            .max_h(px(480.))
            .overflow_y_scroll()
            .p(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .shadow_lg()
            .text_size(px(13.))
            .text_color(t.text_on(Text::Main, popup))
            .on_mouse_down_out(cx.listener(|s, _, _, cx| s.close_menu(cx)));
        for (ix, item) in menu.items.iter().enumerate() {
            card = match item {
                Item::Separator => {
                    card.child(div().h(px(1.)).mx(px(-4.)).my(px(2.)).bg(t.hairline))
                }
                Item::Action {
                    icon: glyph,
                    label,
                    destructive,
                    command,
                    run,
                } => {
                    let run = run.clone();
                    let keys = command
                        .map(|id| cx.global::<Keymap>().combo(id))
                        .filter(|combo| !combo.is_empty())
                        .map(badge);
                    card.child(
                        div()
                            .id(("menu-item", ix))
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(7.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .cursor_pointer()
                            .text_color(if *destructive {
                                colors.destructive
                            } else {
                                colors.row
                            })
                            .hover_fade(
                                format!("menu-item-{ix}"),
                                gpui::transparent_black(),
                                t.layer(Fill::Active),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| s.run_menu_item(&run, w, cx)))
                            .child(icon(glyph).size(px(16.)).flex_none().text_color(
                                if *destructive {
                                    colors.destructive_icon
                                } else {
                                    colors.icon
                                },
                            ))
                            .child(
                                div()
                                    .when(has_commands, |name| {
                                        name.flex_1().min_w(px(0.)).truncate()
                                    })
                                    .child(label.clone()),
                            )
                            .when_some(keys, |row, keys| {
                                row.child(div().flex_none().child(crate::picker::kbd(
                                    keys.into(),
                                    &t,
                                    &MenuRowColors::KEY,
                                )))
                            }),
                    )
                }
            };
        }
        Some(
            deferred(
                anchored()
                    .position(menu.position)
                    .snap_to_window_with_margin(px(super::tabs_ui::POPOVER_MARGIN))
                    .child(card),
            )
            .priority(2)
            .into_any_element(),
        )
    }

    /// The terminal font menu: the monospace families installed on this Mac, by name.
    pub(crate) fn open_font_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let current = self.settings.terminal_font_family.clone();
        let mut names = monospace_families(cx.text_system().all_font_names());
        names.retain(|n| n != crate::theme::MONO_FONT);
        names.insert(0, crate::theme::MONO_FONT.to_owned());
        let items = names
            .into_iter()
            .map(|name| {
                let chosen = current.as_deref().unwrap_or(crate::theme::MONO_FONT) == name;
                let label = if chosen {
                    format!("{name}  ✓")
                } else {
                    name.clone()
                };
                action(icons::TERMINAL, label, move |s, _, cx| {
                    let family = (name != crate::theme::MONO_FONT).then(|| name.clone());
                    s.set_terminal_font(family, cx);
                })
            })
            .collect();
        self.open_context_menu(position, items, cx);
    }
}

/// Families a terminal can use: fixed-width by name (gpui exposes no monospace flag). Nerd Font
/// "Propo" variants are proportional and left out; capped so the menu fits on screen.
fn monospace_families(all: Vec<String>) -> Vec<String> {
    const KNOWN: [&str; 6] = [
        "Menlo",
        "Monaco",
        "Courier",
        "Courier New",
        "SF Mono",
        "PT Mono",
    ];
    let mut names: Vec<String> = all
        .into_iter()
        .filter(|n| {
            (n.contains("Mono") || n.contains("Code") || KNOWN.contains(&n.as_str()))
                && !n.contains("Propo")
                && !n.starts_with('.')
        })
        .collect();
    names.sort();
    names.dedup();
    names.truncate(30);
    names
}

/// A context menu row's colours: on the popup at rest, and on the active fill it takes under
/// the pointer.
struct MenuRowColors {
    row: Hsla,
    destructive: Hsla,
    icon: Hsla,
    destructive_icon: Hsla,
}

impl MenuRowColors {
    /// A row at rest, and under the pointer.
    const ROW: [Surface; 2] = [
        Surface::on(Ground::Popup, Fill::None),
        Surface::on(Ground::Popup, Fill::Active),
    ];
    /// A row's key chip: the hover fill on the row at rest, and on its active fill under the
    /// pointer.
    const KEY: [Surface; 2] = [
        Surface::on(Ground::Popup, Fill::Hover),
        Surface::on(Ground::Popup, Fill::HoverOnActive),
    ];

    fn of(t: &Theme) -> Self {
        let [rest, pointed] = Self::ROW;
        MenuRowColors {
            row: t.text_on_hover(Text::MenuRow, rest, pointed),
            destructive: t.text_on_hover(Text::Plain(Status::Danger), rest, pointed),
            icon: t.mark_on_hover(Mark::Icon, rest, pointed),
            destructive_icon: t.mark_on_hover(Mark::Status(Status::Danger), rest, pointed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::tests::{every_look, ratio_on};

    #[test]
    fn a_menu_rows_words_icons_and_key_chip_hold_at_rest_and_under_the_pointer() {
        for t in every_look() {
            let c = MenuRowColors::of(&t);
            for on in MenuRowColors::ROW {
                for (what, color, floor) in [
                    ("row", c.row, 4.5),
                    ("destructive", c.destructive, 4.5),
                    ("icon", c.icon, 3.0),
                    ("destructive icon", c.destructive_icon, 3.0),
                ] {
                    let r = ratio_on(&t, color, on);
                    assert!(r >= floor, "{:?} {what} on {on:?}: {r:.2}", t.look());
                }
            }
            let key = crate::picker::kbd_color(&t, &MenuRowColors::KEY);
            for on in MenuRowColors::KEY {
                let r = ratio_on(&t, key, on);
                assert!(r >= 4.5, "{:?} key on {on:?}: {r:.2}", t.look());
            }
            // An icon is a mark: the icon colour, and the danger mark on a destructive row.
            let [rest, _] = MenuRowColors::ROW;
            assert_eq!(c.icon, t.mark_on(Mark::Icon, rest), "{:?}", t.look());
            let red = t.mark_on(Mark::Status(Status::Danger), rest);
            assert_eq!(c.destructive_icon, red, "{:?}", t.look());
        }
    }
}

#[cfg(test)]
mod font_tests {
    use super::monospace_families;

    #[test]
    fn keeps_fixed_width_families_and_drops_proportional_nerd_variants() {
        let all = [
            "JetBrainsMono Nerd Font Mono",
            "JetBrainsMono Nerd Font Propo",
            "Helvetica",
            "Menlo",
            "Fira Code",
            ".SF NS Mono",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            monospace_families(all),
            ["Fira Code", "JetBrainsMono Nerd Font Mono", "Menlo"]
        );
    }
}
