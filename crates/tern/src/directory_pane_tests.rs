//! The directory pane as a view drives it: ask, run the ask, accept the answer. Every rule is
//! shown over both file sources, the Mac's own files on a temporary folder and SFTP against the
//! in-process server.
#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../../tern-ssh/tests/common/mod.rs"]
mod common;

use std::any::Any;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use tern_ssh::{LocalFs, SftpFiles};

use super::*;

/// A source with a folder to work in: `dir` as the source names it, `disk` where it really is.
struct Rig {
    source: Arc<dyn FileSource>,
    dir: String,
    disk: PathBuf,
    _keep: Vec<Box<dyn Any>>,
}

async fn mac() -> Rig {
    let root = tempfile::tempdir().unwrap();
    let disk = root.path().join("work");
    std::fs::create_dir(&disk).unwrap();
    Rig {
        source: Arc::new(LocalFs::new()),
        dir: disk.to_str().unwrap().to_owned(),
        disk,
        _keep: vec![Box::new(root)],
    }
}

async fn host() -> Rig {
    let remote = tempfile::tempdir().unwrap();
    std::fs::create_dir(remote.path().join("home")).unwrap();
    let keys = tempfile::tempdir().unwrap();
    let server = common::serve_sftp(remote.path().to_path_buf()).await;
    let live = common::start(common::spec(server.port, &keys))
        .await
        .unwrap();
    let sftp = live.handle.open_sftp().await.unwrap();
    Rig {
        source: Arc::new(SftpFiles::new("host", sftp)),
        dir: "/home".to_owned(),
        disk: remote.path().join("home"),
        _keep: vec![
            Box::new(remote),
            Box::new(keys),
            Box::new(live),
            Box::new(server),
        ],
    }
}

impl Rig {
    fn touch(&self, name: &str, bytes: usize) {
        std::fs::write(self.disk.join(name), vec![b'x'; bytes]).unwrap();
    }

    fn at(&self, name: &str) -> String {
        format!("{}/{name}", self.dir)
    }

    /// Asks for `place`, runs the ask on this source and hands the pane the answer.
    async fn list(&self, pane: &mut DirectoryPane, place: Place) -> Outcome {
        let ask = pane.ask(place);
        let answer = ask
            .run(&tokio::runtime::Handle::current(), self.source.clone())
            .await;
        pane.accept(answer)
    }
}

fn shown(pane: &DirectoryPane) -> Vec<&str> {
    pane.rows().map(|e| e.name.as_str()).collect()
}

fn picked(pane: &DirectoryPane) -> Vec<String> {
    pane.picked().into_iter().map(|e| e.name).collect()
}

fn entry(name: &str, size: u64, secs: u64) -> FileEntry {
    FileEntry {
        name: name.into(),
        path: format!("/dir/{name}"),
        is_dir: false,
        is_symlink: false,
        size,
        modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)),
    }
}

async fn both(check: impl AsyncFn(Rig)) {
    check(mac().await).await;
    check(host().await).await;
}

#[tokio::test]
async fn a_slow_listing_of_a_folder_the_person_left_never_replaces_the_one_they_moved_to() {
    both(async |rig| {
        std::fs::create_dir(rig.disk.join("a")).unwrap();
        std::fs::create_dir(rig.disk.join("b")).unwrap();
        std::fs::write(rig.disk.join("a/from_a.txt"), "a").unwrap();
        std::fs::write(rig.disk.join("b/from_b.txt"), "b").unwrap();
        let rt = tokio::runtime::Handle::current();
        let mut pane = DirectoryPane::new(false);

        let to_a = pane.ask(Place::Path(rig.at("a")));
        let to_b = pane.ask(Place::Path(rig.at("b")));
        let from_b = to_b.run(&rt, rig.source.clone()).await;
        assert!(matches!(pane.accept(from_b), Outcome::Listed { .. }));
        let from_a = to_a.run(&rt, rig.source.clone()).await;
        assert!(matches!(pane.accept(from_a), Outcome::Stale));

        assert_eq!(pane.cwd, rig.at("b"));
        assert_eq!(shown(&pane), ["from_b.txt"]);
    })
    .await;
}

#[tokio::test]
async fn a_failed_answer_to_an_ask_the_person_has_left_is_stale_too() {
    both(async |rig| {
        let rt = tokio::runtime::Handle::current();
        let mut pane = DirectoryPane::new(false);
        let to_missing = pane.ask(Place::Path(rig.at("missing")));
        let to_here = pane.ask(Place::Path(rig.dir.clone()));
        let from_missing = to_missing.run(&rt, rig.source.clone()).await;
        let from_here = to_here.run(&rt, rig.source.clone()).await;
        assert!(matches!(pane.accept(from_here), Outcome::Listed { .. }));
        assert!(matches!(pane.accept(from_missing), Outcome::Stale));
        assert_eq!(pane.cwd, rig.dir);
    })
    .await;
}

#[tokio::test]
async fn a_folder_listed_again_keeps_the_picked_rows_still_there_and_drops_the_gone() {
    both(async |rig| {
        rig.touch("alpha.txt", 6);
        rig.touch("beta.txt", 2);
        let mut pane = DirectoryPane::new(false);
        rig.list(&mut pane, Place::Path(rig.dir.clone())).await;
        pane.click_row(0, false, false);
        pane.click_row(1, true, false);
        assert_eq!(picked(&pane), ["alpha.txt", "beta.txt"]);

        std::fs::remove_file(rig.disk.join("beta.txt")).unwrap();
        rig.touch("gamma.txt", 1);
        let again = rig.list(&mut pane, Place::Path(rig.dir.clone())).await;

        assert!(matches!(again, Outcome::Listed { moved: false }));
        assert_eq!(picked(&pane), ["alpha.txt"]);
    })
    .await;
}

#[tokio::test]
async fn moving_to_another_folder_picks_nothing() {
    both(async |rig| {
        rig.touch("alpha.txt", 6);
        std::fs::create_dir(rig.disk.join("sub")).unwrap();
        std::fs::write(rig.disk.join("sub/alpha.txt"), "x").unwrap();
        let mut pane = DirectoryPane::new(false);
        rig.list(&mut pane, Place::Path(rig.dir.clone())).await;
        pane.click_row(1, false, false);
        assert_eq!(picked(&pane), ["alpha.txt"]);

        let there = rig.list(&mut pane, Place::Path(rig.at("sub"))).await;

        assert!(matches!(there, Outcome::Listed { moved: true }));
        assert!(pane.picked().is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_row_number_counts_the_rows_shown_when_a_dotfile_is_hidden_above_it() {
    both(async |rig| {
        rig.touch(".env", 1);
        rig.touch("alpha.txt", 1);
        rig.touch("beta.txt", 1);
        let mut pane = DirectoryPane::new(false);
        rig.list(&mut pane, Place::Path(rig.dir.clone())).await;
        assert_eq!(shown(&pane), ["alpha.txt", "beta.txt"]);
        assert_eq!(pane.visible_len(), 2);

        pane.click_row(1, false, false);
        assert_eq!(picked(&pane), ["beta.txt"], "row 1 is the second row shown");
        pane.step(-1);
        assert_eq!(picked(&pane), ["alpha.txt"]);
        assert_eq!(pane.row(0).unwrap().name, "alpha.txt");
        assert!(pane.row(2).is_none());
    })
    .await;
}

#[tokio::test]
async fn a_failed_listing_leaves_the_folder_shown_and_ends_the_wait() {
    both(async |rig| {
        rig.touch("keep.txt", 1);
        let mut pane = DirectoryPane::new(true);
        rig.list(&mut pane, Place::Path(rig.dir.clone())).await;

        let failed = rig.list(&mut pane, Place::Path(rig.at("nope"))).await;

        assert!(matches!(failed, Outcome::Failed(FileError::NotFound(_))));
        assert_eq!(pane.cwd, rig.dir);
        assert_eq!(shown(&pane), ["keep.txt"]);
        assert!(!pane.busy());
    })
    .await;
}

#[tokio::test]
async fn home_is_listed_where_the_host_says_it_is() {
    let rig = host().await;
    rig.touch("hello.txt", 1);
    let mut pane = DirectoryPane::new(true);

    rig.list(&mut pane, Place::Home).await;

    assert_eq!(pane.cwd, "/home");
    assert_eq!(shown(&pane), ["hello.txt"]);
}

#[tokio::test]
async fn dotfiles_and_sorting_apply_to_every_listing() {
    both(async |rig| {
        rig.touch(".env", 6);
        rig.touch("alpha.txt", 5);
        rig.touch("beta.txt", 2);
        let mut pane = DirectoryPane::new(false);
        rig.list(&mut pane, Place::Path(rig.dir.clone())).await;
        assert_eq!(shown(&pane), ["alpha.txt", "beta.txt"]);

        pane.set_show_hidden(true);
        pane.sort_by(SortKey::Size);
        rig.list(&mut pane, Place::Path(rig.dir.clone())).await;
        assert_eq!(shown(&pane), ["beta.txt", "alpha.txt", ".env"]);

        pane.click_row(2, false, false);
        pane.set_show_hidden(false);
        assert!(pane.picked().is_empty(), "a row hidden is no longer picked");
    })
    .await;
}

#[test]
fn sort_by_name_size_and_modified_is_stable() {
    let mut pane = DirectoryPane::new(true);
    let ask = pane.ask(Place::Path("/dir".into()));
    pane.accept(Answer::listed(
        ask.ticket(),
        "/dir",
        vec![
            entry("b.txt", 200, 100),
            entry("a.txt", 100, 300),
            entry("c.txt", 150, 200),
        ],
    ));
    assert_eq!(shown(&pane), ["a.txt", "b.txt", "c.txt"]);
    pane.sort_by(SortKey::Size);
    assert_eq!(shown(&pane), ["a.txt", "c.txt", "b.txt"]);
    pane.sort_by(SortKey::Modified);
    assert_eq!(shown(&pane), ["b.txt", "c.txt", "a.txt"]);
}
