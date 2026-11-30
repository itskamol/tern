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
fn focus_change_keeps_folder_sort_dotfiles_and_picked_rows_without_relisting() {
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

    // Come back to pane 1: its directory pane is kept intact immediately without re-listing.
    app.update(|cx| {
        panel.update(cx, |p, cx| {
            p.model.focus(Some(1));
            p.update_listing(cx);
        });
    });
    app.read(|cx| {
        let p = panel.read(cx);
        assert_eq!(p.load(), Load::Ready);
        let d = p.model.dir().unwrap();
        assert_eq!(d.cwd, path_a);
        assert_eq!(d.sort.key, SortKey::Size);
        assert!(d.show_hidden());
        let names: Vec<&str> = (0..d.visible_len())
            .map(|i| d.row(i).unwrap().name.as_str())
            .collect();
        assert_eq!(names, vec!["small.txt", ".env", "large.txt"]);
        let picked: Vec<String> = p.picked_entries().into_iter().map(|e| e.name).collect();
        assert_eq!(picked, vec!["small.txt", ".env"]);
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
