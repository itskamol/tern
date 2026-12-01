// Adapted from zeron crates/ui/src/shell/command_palette.rs (palette card and overlay) (MIT).
//! "Import from ~/.ssh/config…": an overlay entity listing the config's hosts, and a one-time
//! copy of the checked ones into `hosts.json` through [`SavedConnections`]. There is no link
//! back: later edits to `~/.ssh/config` do not reach tern, and tern never writes that file.

use crate::theme::surface::{Fill, Surface, Text};

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    anchored, deferred, div, point, px,
};
use tern_ssh::HostEntry;

use crate::connections::Connection;
use crate::host_description::HostDescription;
use crate::hover::HoverFade as _;
use crate::picker;
use crate::saved_connections::{Origin, SavedConnections};
use crate::shell::connections_ui::{button, note};
use crate::theme::Theme;

/// What the import sheet asks its host (`Shell`) to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportSheetEvent {
    Close,
    Imported { count: usize },
    Failed(String),
}

struct Row {
    host: HostEntry,
    checked: bool,
    /// A connection with this name is already in tern, so importing would collide.
    imported: bool,
}

/// The import sheet overlay entity: owns its rows, focus, theme, drawing and key handling.
pub struct ImportSheet {
    rows: Vec<Row>,
    local_user: String,
    focus: FocusHandle,
    theme: Theme,
}

impl EventEmitter<ImportSheetEvent> for ImportSheet {}

impl Focusable for ImportSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ImportSheet {
    /// Opens over this Mac's `~/.ssh/config` hosts and current `USER`.
    pub fn new(theme: Theme, cx: &mut Context<Self>) -> Self {
        Self::with_hosts(
            tern_ssh::load_ssh_config_hosts(),
            std::env::var("USER").unwrap_or_default(),
            theme,
            cx,
        )
    }

    /// Opens over the given `config` hosts, using `local_user` when a host has no `User`.
    pub fn with_hosts(
        config: Vec<HostEntry>,
        local_user: String,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Self {
        let saved = SavedConnections::global(cx);
        let rows = rows(config, saved.read(cx).list());
        Self {
            rows,
            local_user,
            focus: cx.focus_handle(),
            theme,
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn toggle_row(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(ix)
            && !row.imported
        {
            row.checked = !row.checked;
            cx.notify();
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let fresh = to_import(&self.rows, &self.local_user);
        if fresh.is_empty() {
            cx.emit(ImportSheetEvent::Close);
            return;
        }
        let count = fresh.len();
        let saved = SavedConnections::global(cx);
        // Copied from this Mac's own ~/.ssh/config, which runs these already (Origin::Local).
        match saved.update(cx, |saved, cx| saved.import(fresh, Origin::Local, cx)) {
            Ok(Some(_)) => cx.emit(ImportSheetEvent::Imported { count }),
            Ok(None) => cx.emit(ImportSheetEvent::Close),
            Err(e) => cx.emit(ImportSheetEvent::Failed(e.to_string())),
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => cx.emit(ImportSheetEvent::Close),
            "enter" => self.submit(cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for ImportSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.theme;
        let viewport = window.viewport_size();
        let chosen = self
            .rows
            .iter()
            .filter(|r| r.checked && !r.imported)
            .count();
        let mut list = div()
            .id("import-list")
            .max_h(px(picker::results_height(viewport)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .py(px(8.));
        if self.rows.is_empty() {
            list = list.child(
                div()
                    .py(px(24.))
                    .flex()
                    .justify_center()
                    .text_sm()
                    .text_color(t.text_on(Text::Muted, Surface::POPUP))
                    .child("No hosts found in ~/.ssh/config"),
            );
        }
        for (ix, r) in self.rows.iter().enumerate() {
            let off = r.imported;
            let on = r.checked && !off;
            // Only in `~/.ssh/config`: no Saved connection, so no group, tags or prod.
            let host = HostDescription::unsaved(
                &r.host.alias,
                r.host.user.as_deref(),
                &r.host.host_name,
                r.host.port,
                None,
            );
            // A row's address is asked on each surface the row is drawn on; the name is the
            // sheet's own main text, asked on the popup.
            let row_surfaces = import_row_surfaces(off);
            list = list.child(
                div()
                    .id(("import-row", ix))
                    .px(px(8.))
                    .py(px(4.))
                    .min_h(px(30.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when(!off, |el| {
                        el.cursor_pointer()
                            .hover_fade(
                                format!("import-row-{ix}"),
                                gpui::transparent_black(),
                                t.row_hover,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_row(ix, cx)))
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(14.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if on { t.accent } else { t.border })
                            .when(on, |el| el.bg(t.layer(Fill::Accent)))
                            .when(off, |el| el.opacity(0.4)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .when(off, |el| {
                                el.text_color(t.text_on(Text::Secondary, Surface::POPUP))
                            })
                            .child(SharedString::from(host.name)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(t.text_on_each(Text::Muted, row_surfaces))
                            .child(SharedString::from(if off {
                                "Already in tern".to_owned()
                            } else {
                                host.address
                            })),
                    ),
            );
        }
        let label = match chosen {
            0 => "Import".to_owned(),
            n => format!("Import {n}"),
        };
        let card = div()
            .id("import-sheet")
            .track_focus(&self.focus)
            .w(px(520.0_f32.min(f32::from(viewport.width) - 32.0)))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .border_1()
            .border_color(t.border)
            .bg(t.popup)
            .text_color(t.text_on(Text::Main, Surface::POPUP))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .px(px(16.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(t.hairline)
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).child("Import from ~/.ssh/config"))
                    .child(note(
                        "Copies the checked Hosts into tern as Saved connections; ~/.ssh/config is never changed. Edit a Saved connection afterwards to allow systemd services for Agents.",
                        t,
                    )),
            )
            .child(list)
            .child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(t.hairline)
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button("import-cancel", "Cancel", false, t)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ImportSheetEvent::Close))),
                    )
                    .child(
                        button("import-go", label, chosen > 0, t)
                            .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                    ),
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

/// The sheet's rows: every config host, ticked unless tern already has a connection by that
/// name.
fn rows(config: Vec<HostEntry>, connections: &[Connection]) -> Vec<Row> {
    config
        .into_iter()
        .map(|host| {
            let imported = connections.iter().any(|c| c.name == host.alias);
            Row {
                host,
                checked: !imported,
                imported,
            }
        })
        .collect()
}

/// The connections the checked rows become. A host without a `User` gets the local user, as
/// `ssh` would use it.
fn to_import(rows: &[Row], local_user: &str) -> Vec<Connection> {
    rows.iter()
        .filter(|r| r.checked && !r.imported)
        .map(|r| {
            let mut c = Connection::from_entry(&r.host);
            if c.user.is_empty() {
                c.user = local_user.to_owned();
            }
            c
        })
        .collect()
}

/// What an import row is drawn on: a row that can be picked, on the popup and on the hover fill
/// under the pointer; a row already in tern, on the popup only.
fn import_row_surfaces(off: bool) -> &'static [Surface] {
    const PICKABLE: [Surface; 2] = [Surface::POPUP, Surface::POPUP_FIELD];
    if off { &[Surface::POPUP] } else { &PICKABLE }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use gpui::{AnyWindowHandle, Focusable as _, TestAppContext, VisualTestContext, WindowHandle};
    use tern_ssh::HostEntry;

    use super::{ImportSheet, ImportSheetEvent, Text, import_row_surfaces};
    use crate::connections::Connection;
    use crate::saved_connections::{CatalogChanged, SavedConnections};
    use crate::theme::Theme;
    use crate::theme::tests::{every_look, ratio_on};

    #[test]
    fn an_import_rows_address_holds_at_rest_and_under_the_pointer() {
        for t in every_look() {
            for off in [true, false] {
                let surfaces = import_row_surfaces(off);
                let address = t.text_on_each(Text::Muted, surfaces);
                for &on in surfaces {
                    let r = ratio_on(&t, address, on);
                    assert!(r >= 4.5, "{:?} off {off} {on:?}: {r:.2}", t.look());
                }
            }
        }
    }

    fn entry(alias: &str, user: Option<&str>) -> HostEntry {
        HostEntry {
            alias: alias.into(),
            host_name: format!("{alias}.example.com"),
            port: 2200,
            user: user.map(Into::into),
            identity_files: vec![PathBuf::from("/k/id")],
            proxy_command: Some("ssh -W %h:%p bastion".into()),
            ..Default::default()
        }
    }

    fn existing(name: &str) -> Connection {
        Connection::from_entry(&entry(name, Some("root")))
    }

    struct Harness {
        handle: WindowHandle<ImportSheet>,
        vcx: VisualTestContext,
        events: Rc<RefCell<Vec<ImportSheetEvent>>>,
        changes: Rc<RefCell<usize>>,
        dir: tempfile::TempDir,
    }

    fn open_sheet(cx: &mut TestAppContext, seed: &[Connection], config: Vec<HostEntry>) -> Harness {
        let dir = tempfile::tempdir().unwrap();
        let catalog_changes: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));
        let change_sink = catalog_changes.clone();
        cx.update(|cx| {
            let saved = SavedConnections::install_seeded(dir.path(), seed, cx);
            cx.subscribe(&saved, move |_, _: &CatalogChanged, _| {
                *change_sink.borrow_mut() += 1;
            })
            .detach();
        });
        let events: Rc<RefCell<Vec<ImportSheetEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let handle = cx.add_window(|window, cx| {
            let entity = cx.entity();
            cx.subscribe(&entity, move |_, _, event: &ImportSheetEvent, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
            let view = ImportSheet::with_hosts(config, "me".into(), Theme::zeron_dark(), cx);
            window.focus(&view.focus_handle(cx), cx);
            view
        });
        let window: AnyWindowHandle = handle.into();
        let vcx = VisualTestContext::from_window(window, cx);
        Harness {
            handle,
            vcx,
            events,
            changes: catalog_changes,
            dir,
        }
    }

    #[gpui::test]
    fn hosts_already_in_tern_are_disabled_and_the_rest_ticked(cx: &mut TestAppContext) {
        let mut h = open_sheet(
            cx,
            &[existing("db")],
            vec![entry("web", None), entry("db", None)],
        );
        let root = h.handle.root(&mut h.vcx).expect("root");
        root.read_with(&h.vcx, |sheet, _| {
            assert!(sheet.rows[0].checked && !sheet.rows[0].imported);
            assert!(!sheet.rows[1].checked && sheet.rows[1].imported);
        });
    }

    #[gpui::test]
    fn toggling_row_flips_checked_and_ignores_already_imported(cx: &mut TestAppContext) {
        let mut h = open_sheet(
            cx,
            &[existing("db")],
            vec![entry("web", None), entry("db", None)],
        );
        let root = h.handle.root(&mut h.vcx).expect("root");
        h.vcx.update(|_, cx| {
            root.update(cx, |sheet, cx| {
                sheet.toggle_row(0, cx);
                sheet.toggle_row(1, cx);
            });
        });
        root.read_with(&h.vcx, |sheet, _| {
            assert!(!sheet.rows[0].checked);
            assert!(!sheet.rows[1].checked);
        });
    }

    #[gpui::test]
    fn escape_closes_without_changing_saved_connections(cx: &mut TestAppContext) {
        let mut h = open_sheet(cx, &[existing("old")], vec![entry("web", Some("deploy"))]);
        h.vcx.simulate_keystrokes("escape");
        assert_eq!(h.events.borrow().as_slice(), [ImportSheetEvent::Close]);
        assert_eq!(*h.changes.borrow(), 0);
        h.vcx.read(|cx| {
            let names: Vec<&str> = SavedConnections::global(cx)
                .read(cx)
                .list()
                .iter()
                .map(|c| c.name.as_str())
                .collect();
            assert_eq!(names, ["old"]);
        });
    }

    #[gpui::test]
    fn enter_imports_checked_hosts_through_catalog_and_undo_reverts(cx: &mut TestAppContext) {
        let mut h = open_sheet(
            cx,
            &[existing("old")],
            vec![
                entry("web", Some("deploy")),
                entry("db", None),
                entry("skip", Some("ops")),
                entry("old", None),
            ],
        );
        let root = h.handle.root(&mut h.vcx).expect("root");
        h.vcx.update(|_, cx| {
            root.update(cx, |sheet, cx| {
                sheet.toggle_row(2, cx);
            });
        });

        h.vcx.simulate_keystrokes("enter");

        assert_eq!(
            h.events.borrow().as_slice(),
            [ImportSheetEvent::Imported { count: 2 }]
        );
        assert_eq!(*h.changes.borrow(), 1);
        h.vcx.read(|cx| {
            let list = SavedConnections::global(cx).read(cx).list().to_vec();
            let names: Vec<&str> = list.iter().map(|c| c.name.as_str()).collect();
            assert_eq!(names, ["old", "web", "db"]);

            let web = &list[1];
            assert_eq!(
                (web.name.as_str(), web.user.as_str(), web.port),
                ("web", "deploy", 2200)
            );
            assert_eq!(web.host, "web.example.com");
            assert_eq!(web.identity_file.as_deref(), Some("/k/id"));
            assert_eq!(web.proxy_command.as_deref(), Some("ssh -W %h:%p bastion"));

            // A host with no User takes the local user.
            assert_eq!(list[2].user, "me");
        });
        // Written through the catalog's one write path to hosts.json.
        let on_disk = crate::connections::load(h.dir.path()).unwrap();
        assert_eq!(on_disk.len(), 3);

        // Undo reverts the entire import in one step.
        let undone = h.vcx.update(|_, cx| {
            let saved = SavedConnections::global(cx);
            saved.update(cx, |s, cx| s.undo(cx)).unwrap()
        });
        assert!(undone.is_some());
        assert_eq!(*h.changes.borrow(), 2);
        h.vcx.read(|cx| {
            let names: Vec<&str> = SavedConnections::global(cx)
                .read(cx)
                .list()
                .iter()
                .map(|c| c.name.as_str())
                .collect();
            assert_eq!(names, ["old"]);
        });
    }

    #[gpui::test]
    fn enter_with_nothing_checked_closes_without_touching_catalog(cx: &mut TestAppContext) {
        let mut h = open_sheet(cx, &[existing("old")], vec![entry("old", None)]);
        h.vcx.simulate_keystrokes("enter");
        assert_eq!(h.events.borrow().as_slice(), [ImportSheetEvent::Close]);
        assert_eq!(*h.changes.borrow(), 0);
    }

    #[gpui::test]
    fn enter_with_unreadable_hosts_json_reports_failure(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hosts.json"), "{not json").unwrap();
        cx.update(|cx| {
            SavedConnections::install(Some(dir.path().to_path_buf()), cx);
        });
        let events: Rc<RefCell<Vec<ImportSheetEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        let handle = cx.add_window(|window, cx| {
            let entity = cx.entity();
            cx.subscribe(&entity, move |_, _, event: &ImportSheetEvent, _| {
                sink.borrow_mut().push(event.clone());
            })
            .detach();
            let view = ImportSheet::with_hosts(
                vec![entry("web", Some("deploy"))],
                "me".into(),
                Theme::zeron_dark(),
                cx,
            );
            window.focus(&view.focus_handle(cx), cx);
            view
        });
        let window: AnyWindowHandle = handle.into();
        let mut vcx = VisualTestContext::from_window(window, cx);

        vcx.simulate_keystrokes("enter");

        let emitted = events.borrow();
        assert_eq!(emitted.len(), 1);
        assert!(matches!(emitted[0], ImportSheetEvent::Failed(_)));
        // The broken file was not overwritten.
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hosts.json")).unwrap(),
            "{not json"
        );
    }
}
