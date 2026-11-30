//! Scenario tests for [`FilesPanel`]: focus changes, refresh, file changes, and closing panes.
#![allow(clippy::unwrap_used, clippy::disallowed_methods)]

use std::time::{Duration, Instant};

use gpui::AppContext as _;
use tern_ssh::LocalFs;
use tern_term::ShellFolder;

use super::*;
use crate::directory_pane::Change;

fn settle(
    app: &mut gpui::TestApp,
    panel: &Entity<FilesPanel>,
    ready: impl Fn(&FilesPanel) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.run_until_parked();
        if app.read(|cx| ready(panel.read(cx))) {
            return;
        }
        assert!(Instant::now() < deadline, "files panel test timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn focus_change_follows_other_pane_shell_folder_and_refresh_keeps_selection() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    std::fs::write(dir_a.path().join("keep.txt"), b"hello world").unwrap();
    std::fs::write(dir_a.path().join("gone.txt"), b"bye").unwrap();
    std::fs::write(dir_b.path().join("small.txt"), b"1").unwrap();
    std::fs::write(dir_b.path().join("large.txt"), b"1234567890").unwrap();
    let path_a = dir_a.path().to_string_lossy().into_owned();
    let path_b = dir_b.path().to_string_lossy().into_owned();

    let mut app = gpui::TestApp::new();
    let panel = app.update(|cx| {
        crate::platform::SshRuntime::install(cx).unwrap();
        let rt = crate::platform::SshRuntime::handle(cx);
        let transfers = cx.new(|cx| Transfers::new(rt, cx));
        cx.new(|cx| FilesPanel::new(transfers, Theme::zeron_dark(), 300.0, cx))
    });

    let folder_a = ShellFolder {
        host: "web".into(),
        path: path_a.clone(),
    };
    let folder_b = ShellFolder {
        host: "db".into(),
        path: path_b.clone(),
    };
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.pane(1, "web", Link::Connected, Some(&folder_a));
            p.model.pane(2, "db", Link::Connected, Some(&folder_b));
            let e1 = p.model.epoch(1);
            let e2 = p.model.epoch(2);
            p.sources.insert(1, (e1, Arc::new(LocalFs::new())));
            p.sources.insert(2, (e2, Arc::new(LocalFs::new())));
            p.model.focus(Some(1));
            p.update_listing(cx);
        });
    });

    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_a)
    });

    // Pick both rows, remove `gone.txt`, refresh: `keep.txt` stays picked!
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.click_row(0, false, false, cx);
            p.click_row(1, true, false, cx);
            assert_eq!(p.model.picked().len(), 2);
            std::fs::remove_file(dir_a.path().join("gone.txt")).unwrap();
            p.refresh(cx);
        });
    });
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.visible_len() == 1)
    });
    let picked_names: Vec<String> = app.read(|cx| {
        panel
            .read(cx)
            .picked_entries()
            .into_iter()
            .map(|e| e.name)
            .collect()
    });
    assert_eq!(picked_names, vec!["keep.txt"]);

    // Switching focus to pane 2 follows pane 2's Shell folder and supports column sorting.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.focus(Some(2));
            p.update_listing(cx);
        });
    });
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_b)
    });
    app.update(|cx| {
        panel.update(cx, |p, cx| p.sort_by(SortKey::Size, cx));
    });
    let sorted_names: Vec<String> = app.read(|cx| {
        let d = panel.read(cx).model.dir().unwrap();
        (0..d.visible_len())
            .map(|i| d.row(i).unwrap().name.clone())
            .collect()
    });
    assert_eq!(sorted_names, vec!["small.txt", "large.txt"]);
}

#[test]
fn coming_back_to_a_pane_lists_its_folder_again_and_keeps_its_sort_dotfiles_and_picked_rows() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    std::fs::write(dir_a.path().join(".env"), b"12").unwrap();
    std::fs::write(dir_a.path().join("small.txt"), b"1").unwrap();
    std::fs::write(dir_a.path().join("large.txt"), b"1234567890").unwrap();
    std::fs::write(dir_b.path().join("other.txt"), b"hello").unwrap();
    let path_a = dir_a.path().to_string_lossy().into_owned();
    let path_b = dir_b.path().to_string_lossy().into_owned();

    let mut app = gpui::TestApp::new();
    let panel = app.update(|cx| {
        crate::platform::SshRuntime::install(cx).unwrap();
        let rt = crate::platform::SshRuntime::handle(cx);
        let transfers = cx.new(|cx| Transfers::new(rt, cx));
        cx.new(|cx| FilesPanel::new(transfers, Theme::zeron_dark(), 300.0, cx))
    });

    let folder_a = ShellFolder {
        host: "web".into(),
        path: path_a.clone(),
    };
    let folder_b = ShellFolder {
        host: "db".into(),
        path: path_b.clone(),
    };
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.pane(1, "web", Link::Connected, Some(&folder_a));
            p.model.pane(2, "db", Link::Connected, Some(&folder_b));
            let e1 = p.model.epoch(1);
            let e2 = p.model.epoch(2);
            p.sources.insert(1, (e1, Arc::new(LocalFs::new())));
            p.sources.insert(2, (e2, Arc::new(LocalFs::new())));
            p.model.focus(Some(1));
            p.update_listing(cx);
        });
    });

    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_a)
    });

    // Show dotfiles, sort by size, and pick two rows in pane 1.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.toggle_hidden(cx);
            p.sort_by(SortKey::Size, cx);
            p.click_row(0, false, false, cx);
            p.click_row(1, true, false, cx);
        });
    });

    // Switch focus to pane 2 and wait for its listing.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.focus(Some(2));
            p.update_listing(cx);
        });
    });
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_b)
    });
    app.read(|cx| {
        let p = panel.read(cx);
        let d = p.model.dir().unwrap();
        assert_eq!(d.sort.key, SortKey::Name);
        assert!(!d.show_hidden());
        assert!(p.picked_entries().is_empty());
    });

    // While away, the folder changed behind the panel's back: one row went, one came.
    std::fs::remove_file(dir_a.path().join("large.txt")).unwrap();
    std::fs::write(dir_a.path().join("medium.txt"), b"123").unwrap();

    // Come back to pane 1: its folder is listed again, and its directory pane keeps the sort,
    // the dotfiles choice and the rows still there that were picked.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.focus_pane(Some(1));
            p.update_listing(cx);
        });
    });
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready
            && p.model.dir().is_some_and(|d| {
                d.cwd == path_a
                    && (0..d.visible_len())
                        .any(|i| d.row(i).is_some_and(|e| e.name == "medium.txt"))
            })
    });
    app.read(|cx| {
        let p = panel.read(cx);
        let d = p.model.dir().unwrap();
        assert_eq!(d.sort.key, SortKey::Size);
        assert!(d.show_hidden());
        let names: Vec<&str> = (0..d.visible_len())
            .map(|i| d.row(i).unwrap().name.as_str())
            .collect();
        assert_eq!(names, vec!["small.txt", ".env", "medium.txt"]);
        let picked: Vec<String> = p.picked_entries().into_iter().map(|e| e.name).collect();
        assert_eq!(picked, vec!["small.txt", ".env"]);
    });

    // An unfinished rename in pane 1 survives leaving it and coming back too.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.click_row(0, false, false, cx);
            assert!(p.model.start_rename().is_some());
            p.focus_pane(Some(2));
            p.update_listing(cx);
        });
    });
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_b)
    });
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.focus_pane(Some(1));
            p.update_listing(cx);
        });
    });
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == path_a)
    });
    app.read(|cx| {
        let rename = panel.read(cx).model.edit().cloned();
        assert!(
            matches!(rename, Some(crate::files_panel_model::Edit::Rename(path)) if path.ends_with("small.txt")),
            "the rename is still open on its row"
        );
    });

    // Closing pane 1 drops its directory pane and load state.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.keep_only(&[2]);
            p.loads.retain(|id, _| *id == 2);
            p.model.focus(Some(2));
            p.update_listing(cx);
        });
    });
    app.read(|cx| {
        let p = panel.read(cx);
        assert!(p.model.dir_for(1).is_none());
        assert!(p.model.dir_for(2).is_some());
    });
}

#[test]
fn a_change_lists_the_folder_again_and_a_failed_one_is_an_alert() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
    std::fs::write(dir.path().join("b.txt"), b"b").unwrap();
    let path = dir.path().to_string_lossy().into_owned();
    let at = |name: &str| format!("{path}/{name}");
    let folder = ShellFolder {
        host: "web".into(),
        path: path.clone(),
    };
    let mut app = gpui::TestApp::new();
    let panel = app.update(|cx| {
        crate::platform::SshRuntime::install(cx).unwrap();
        crate::activity_log::ActivityLog::install(cx);
        let rt = crate::platform::SshRuntime::handle(cx);
        let transfers = cx.new(|cx| Transfers::new(rt, cx));
        cx.new(|cx| FilesPanel::new(transfers, Theme::zeron_dark(), 300.0, cx))
    });
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.pane(1, "web", Link::Connected, Some(&folder));
            let e = p.model.epoch(1);
            p.sources.insert(1, (e, Arc::new(LocalFs::new())));
            p.model.focus(Some(1));
            p.update_listing(cx);
        });
    });
    let names = |p: &FilesPanel| -> Vec<String> {
        p.model.dir().map_or_else(Vec::new, |d| {
            (0..d.visible_len())
                .filter_map(|i| d.row(i).map(|e| e.name.clone()))
                .collect()
        })
    };
    settle(&mut app, &panel, |p| names(p).len() == 2);

    let gone = Change::Delete {
        paths: vec![at("a.txt")],
    };
    app.update(|cx| panel.update(cx, |p, cx| p.change(gone, cx)));
    settle(&mut app, &panel, |p| names(p) == ["b.txt"]);
    let raised = |app: &mut gpui::TestApp| -> Vec<(String, bool)> {
        app.read(|cx| {
            ActivityLog::global(cx)
                .read(cx)
                .entries()
                .map(|e| (e.text.clone(), e.failed))
                .collect()
        })
    };
    assert!(
        raised(&mut app).is_empty(),
        "a change that worked says nothing"
    );

    // The folder changed behind the panel's back, so the delete fails, and the listing that
    // follows still shows what is there.
    std::fs::write(dir.path().join("c.txt"), b"c").unwrap();
    let missing = Change::Delete {
        paths: vec![at("a.txt")],
    };
    app.update(|cx| panel.update(cx, |p, cx| p.change(missing, cx)));
    settle(&mut app, &panel, |p| names(p) == ["b.txt", "c.txt"]);
    let alerts = raised(&mut app);
    assert!(
        matches!(alerts.as_slice(), [(text, true)] if text.starts_with("Could not delete: ")),
        "{alerts:?}"
    );

    let bad = Change::Rename {
        from: at("b.txt"),
        name: "x/y".into(),
    };
    app.update(|cx| panel.update(cx, |p, cx| p.change(bad, cx)));
    let alerts = raised(&mut app);
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[1], ("\"x/y\" is not a name".to_owned(), true));
    assert_eq!(app.read(|cx| names(panel.read(cx))), ["b.txt", "c.txt"]);
}

/// A sibling view beside the Files panel, standing in for a Session with the keyboard.
struct PanelHost {
    sibling_focus: FocusHandle,
    sibling_keys: Vec<String>,
    panel: Entity<FilesPanel>,
}

impl gpui::Render for PanelHost {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{InteractiveElement as _, KeyDownEvent, ParentElement as _, Styled as _, div};
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .id("session-stand-in")
                    .track_focus(&self.sibling_focus)
                    .flex_1()
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, _| {
                        this.sibling_keys.push(e.keystroke.key.clone());
                    })),
            )
            .child(self.panel.clone())
    }
}

fn open_host(
    path: &str,
) -> (
    gpui::TestApp,
    gpui::WindowHandle<PanelHost>,
    Entity<FilesPanel>,
) {
    let mut app = gpui::TestApp::new();
    let folder = ShellFolder {
        host: "web".into(),
        path: path.to_owned(),
    };
    let handle = app.update(|cx| {
        cx.bind_keys(crate::text_input::bindings());
        crate::platform::SshRuntime::install(cx).unwrap();
        crate::activity_log::ActivityLog::install(cx);
        cx.open_window(gpui::WindowOptions::default(), |_window, cx| {
            let rt = crate::platform::SshRuntime::handle(cx);
            let transfers = cx.new(|cx| Transfers::new(rt, cx));
            let panel = cx.new(|cx| FilesPanel::new(transfers, Theme::zeron_dark(), 300.0, cx));
            panel.update(cx, |p, cx| {
                p.model.pane(1, "web", Link::Connected, Some(&folder));
                let e = p.model.epoch(1);
                p.sources.insert(1, (e, Arc::new(LocalFs::new())));
                p.model.focus(Some(1));
                p.update_listing(cx);
            });
            cx.new(|cx| PanelHost {
                sibling_focus: cx.focus_handle(),
                sibling_keys: Vec::new(),
                panel,
            })
        })
        .unwrap()
    });
    let panel = app.read(|cx| handle.read(cx).unwrap().panel.clone());
    let expected = path.to_owned();
    settle(&mut app, &panel, |p| {
        p.load() == Load::Ready && p.model.dir().is_some_and(|d| d.cwd == expected)
    });
    (app, handle, panel)
}

fn send_keys(app: &mut gpui::TestApp, handle: gpui::WindowHandle<PanelHost>, keys: &[&str]) {
    for k in keys {
        let ks = gpui::Keystroke::parse(k).unwrap();
        app.update(|cx| {
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_keystroke(ks, cx);
            })
            .unwrap();
        });
        app.run_until_parked();
    }
}

fn type_text(app: &mut gpui::TestApp, handle: gpui::WindowHandle<PanelHost>, text: &str) {
    for ch in text.chars() {
        let key = ch.to_string();
        let ks = gpui::Keystroke {
            modifiers: gpui::Modifiers::default(),
            key: key.clone(),
            key_char: Some(key),
        };
        app.update(|cx| {
            cx.update_window(handle.into(), |_, window, cx| {
                window.dispatch_keystroke(ks, cx);
            })
            .unwrap();
        });
        app.run_until_parked();
    }
}

#[test]
fn arrow_keys_move_and_extend_pick_only_while_the_panel_has_the_keyboard() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
    std::fs::write(dir.path().join("b.txt"), b"b").unwrap();
    std::fs::write(dir.path().join("c.txt"), b"c").unwrap();
    let path = dir.path().to_string_lossy().into_owned();
    let (mut app, handle, panel) = open_host(&path);

    let picked = |app: &gpui::TestApp| -> Vec<String> {
        app.read(|cx| {
            panel
                .read(cx)
                .picked_entries()
                .into_iter()
                .map(|e| e.name)
                .collect()
        })
    };

    // Focus the sibling (standing in for a Session): keys reach it, never the Files panel.
    app.update(|cx| {
        handle
            .update(cx, |h, window, cx| {
                window.focus(&h.sibling_focus, cx);
            })
            .unwrap();
    });
    app.run_until_parked();
    send_keys(&mut app, handle, &["down", "shift-down", "up"]);
    assert!(picked(&app).is_empty());
    let seen = app.read(|cx| handle.read(cx).unwrap().sibling_keys.clone());
    assert_eq!(seen, ["down", "down", "up"]);

    // Focus the Files panel: arrow keys move the pick and Shift extends/shrinks it.
    app.update(|cx| {
        handle
            .update(cx, |h, window, cx| {
                let focus = h.panel.read(cx).focus.clone();
                window.focus(&focus, cx);
            })
            .unwrap();
    });
    app.run_until_parked();
    send_keys(&mut app, handle, &["down"]);
    assert_eq!(picked(&app), ["a.txt"]);
    send_keys(&mut app, handle, &["shift-down", "shift-down"]);
    assert_eq!(picked(&app), ["a.txt", "b.txt", "c.txt"]);
    send_keys(&mut app, handle, &["shift-up"]);
    assert_eq!(picked(&app), ["a.txt", "b.txt"]);
    send_keys(&mut app, handle, &["down"]);
    assert_eq!(picked(&app), ["c.txt"]);
    let seen_after = app.read(|cx| handle.read(cx).unwrap().sibling_keys.clone());
    assert_eq!(seen_after, seen, "the sibling saw none of the panel's keys");
}

#[test]
fn new_folder_typed_in_the_row_creates_cancels_and_alerts_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
    let path = dir.path().to_string_lossy().into_owned();
    let (mut app, handle, panel) = open_host(&path);

    let names = |app: &gpui::TestApp| -> Vec<String> {
        app.read(|cx| {
            panel.read(cx).model.dir().map_or_else(Vec::new, |d| {
                (0..d.visible_len())
                    .filter_map(|i| d.row(i).map(|e| e.name.clone()))
                    .collect()
            })
        })
    };
    let alerts = |app: &gpui::TestApp| -> Vec<(String, bool)> {
        app.read(|cx| {
            ActivityLog::global(cx)
                .read(cx)
                .entries()
                .map(|e| (e.text.clone(), e.failed))
                .collect()
        })
    };
    let start_mkdir = |app: &mut gpui::TestApp| {
        app.update(|cx| {
            handle
                .update(cx, |h, window, cx| {
                    h.panel.update(cx, |p, cx| p.start_new_folder(window, cx));
                })
                .unwrap();
        });
        app.run_until_parked();
    };

    // Start New folder, type a name in the row, press Enter: created and listed.
    start_mkdir(&mut app);
    type_text(&mut app, handle, "docs");
    send_keys(&mut app, handle, &["enter"]);
    settle(&mut app, &panel, |p| {
        p.model
            .dir()
            .is_some_and(|d| d.rows().any(|e| e.name == "docs"))
    });
    assert!(dir.path().join("docs").is_dir());
    assert_eq!(names(&app), ["docs", "a.txt"]);
    assert!(alerts(&app).is_empty());

    // Escape cancels without creating anything and hands focus back to the panel.
    start_mkdir(&mut app);
    type_text(&mut app, handle, "nope");
    send_keys(&mut app, handle, &["escape"]);
    assert!(!dir.path().join("nope").exists());

    // Bad name: refused with the Files tab wording as an Alert.
    start_mkdir(&mut app);
    type_text(&mut app, handle, "a/b");
    send_keys(&mut app, handle, &["enter"]);
    let got = alerts(&app);
    assert_eq!(got, vec![("\"a/b\" is not a folder name".to_owned(), true)]);

    // Existing name: fails with the Files tab wording as an Alert and lists again.
    std::fs::write(dir.path().join("b.txt"), b"b").unwrap();
    start_mkdir(&mut app);
    type_text(&mut app, handle, "docs");
    send_keys(&mut app, handle, &["enter"]);
    settle(&mut app, &panel, |p| {
        p.model
            .dir()
            .is_some_and(|d| d.rows().any(|e| e.name == "b.txt"))
    });
    let got = alerts(&app);
    assert_eq!(got.len(), 2);
    assert!(
        got[1].0.starts_with("Could not make the folder: ") && got[1].1,
        "{got:?}"
    );
}
