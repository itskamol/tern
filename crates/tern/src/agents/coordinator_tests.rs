#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::TestApp;
use tokio::io::BufReader;

use super::*;
use crate::agents::protocol::{
    BoundedLineReader, BrokerMessage, BrokerRequest, BrokerResult, ListHostsResponse,
    MAX_FRAME_BYTES, write_json_line,
};
use crate::connections::Spot;
use crate::decisions::DecisionPrompt;
use crate::platform::SshRuntime;
use crate::saved_connections::{CatalogChanged, Origin, SavedConnections};

#[derive(Debug)]
struct DummyAttention;
impl AgentAttention for DummyAttention {
    fn is_app_active(&self) -> bool {
        true
    }
    fn alert_background(&self, _: &AttentionCue) {}
}

fn conn(name: &str) -> Connection {
    Connection {
        name: name.into(),
        host: "10.0.0.1".into(),
        port: 22,
        user: "deploy".into(),
        ..Connection::default()
    }
}

#[cfg(unix)]
fn send_broker_request(sock: &Path, request: BrokerRequest, app: &TestApp) -> BrokerResult {
    let sock = sock.to_path_buf();
    let rt = app.read(SshRuntime::handle);
    let (tx, rx) = async_channel::bounded(1);
    rt.spawn(async move {
        let stream = tokio::net::UnixStream::connect(&sock).await.unwrap();
        let (r, mut w) = stream.into_split();
        write_json_line(&mut w, &request).await.unwrap();
        let mut reader = BoundedLineReader::new(BufReader::new(r));
        loop {
            let line = reader
                .next_line(MAX_FRAME_BYTES)
                .await
                .unwrap()
                .expect("broker closed before response");
            match serde_json::from_str::<BrokerMessage>(&line).unwrap() {
                BrokerMessage::Progress { .. }
                | BrokerMessage::StdoutChunk { .. }
                | BrokerMessage::StderrChunk { .. } => {}
                BrokerMessage::Result(result) => {
                    let _ = tx.send(result).await;
                    break;
                }
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.run_until_parked();
        if let Ok(result) = rx.try_recv() {
            return result;
        }
        assert!(Instant::now() < deadline, "timed out waiting for broker");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn persist_config_refuses_when_store_error_set_and_persists_cleanly_otherwise() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = AgentConfig {
        enabled: true,
        paused: true,
        bypass_permissions: false,
    };

    assert!(matches!(
        persist_config(Some(dir.path()), &cfg, Some("corrupt")),
        Err(StoreError::Unreadable(_))
    ));
    assert!(!dir.path().join(store::FILE_NAME).exists());

    persist_config(Some(dir.path()), &cfg, None).unwrap();
    assert_eq!(store::load(dir.path()).unwrap(), cfg);
}

#[cfg(unix)]
#[test]
fn list_hosts_exposes_all_saved_connections_and_reflects_edits_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestApp::new();
    let coordinator = app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        let decisions = DecisionCenter::install(cx);
        SavedConnections::install_seeded(dir.path(), &[conn("staging"), conn("prod")], cx);
        AgentCoordinator::install_for_test(
            dir.path().to_path_buf(),
            None,
            decisions,
            Arc::new(DummyAttention),
            false,
            cx,
        )
    });
    let sock = socket_path(dir.path());
    app.update(|cx| coordinator.update(cx, |c, cx| c.set_enabled(true, cx).unwrap()));

    let res = send_broker_request(
        &sock,
        BrokerRequest::ListHosts {
            caller: None,
            query: None,
        },
        &app,
    );
    let BrokerResult::Ok { data } = res else {
        panic!("expected list_hosts Ok, got {res:?}");
    };
    let list: ListHostsResponse = serde_json::from_value(data).unwrap();
    let aliases: Vec<&str> = list.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["staging", "prod"]);

    // Deleting a Saved connection in the catalog prunes its Grant immediately.
    app.update(|cx| {
        let saved = vec![conn("staging"), conn("prod")];
        coordinator.update(cx, |c, cx| {
            let fp = GrantFingerprint::for_connection(&saved[0], &saved);
            c.record_grant("staging", fp, cx);
            assert_eq!(c.snapshot().grants.len(), 1);
        });
        SavedConnections::global(cx).update(cx, |saved, cx| saved.remove(0, cx).unwrap());
    });
    app.run_until_parked();
    app.read(|cx| assert!(coordinator.read(cx).snapshot().grants.is_empty()));

    let after = send_broker_request(
        &sock,
        BrokerRequest::ListHosts {
            caller: None,
            query: None,
        },
        &app,
    );
    let BrokerResult::Ok { data } = after else {
        panic!("expected list_hosts Ok, got {after:?}");
    };
    let list: ListHostsResponse = serde_json::from_value(data).unwrap();
    let aliases: Vec<&str> = list.hosts.iter().map(|h| h.alias.as_str()).collect();
    assert_eq!(aliases, vec!["prod"]);
}

#[cfg(unix)]
#[test]
fn broker_start_failure_returns_error_rolls_back_enabled_and_surfaces_startup_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = TestApp::new();
    let sock = socket_path(dir.path());
    std::fs::create_dir(&sock).unwrap();

    let coordinator = app.update(|cx| {
        SshRuntime::install(cx).unwrap();
        let decisions = DecisionCenter::install(cx);
        SavedConnections::install_seeded(dir.path(), &[conn("staging")], cx);
        AgentCoordinator::install_for_test(
            dir.path().to_path_buf(),
            None,
            decisions,
            Arc::new(DummyAttention),
            false,
            cx,
        )
    });

    let err = app.update(|cx| coordinator.update(cx, |c, cx| c.set_enabled(true, cx)));
    let msg = err.expect_err("binding over a directory must fail, never silently succeed");
    assert!(msg.contains("Could not start local Agent broker"), "{msg}");
    app.update(|cx| {
        let c = coordinator.read(cx);
        assert!(!c.snapshot().enabled);
        assert!(!c.has_broker());
    });
    assert!(!store::load(dir.path()).unwrap().enabled);

    store::save(
        dir.path(),
        &AgentConfig {
            enabled: true,
            paused: false,
            bypass_permissions: false,
        },
    )
    .unwrap();
    let startup_err =
        app.update(|cx| coordinator.update(cx, |c, cx| c.load_and_start_for_test(dir.path(), cx)));
    let startup_msg =
        startup_err.expect_err("startup broker bind failure must surface an error/Alert");
    assert!(startup_msg.contains("Could not start local Agent broker"));
    app.update(|cx| {
        let c = coordinator.read(cx);
        assert!(!c.snapshot().enabled);
        assert!(!c.has_broker());
    });
    assert!(store::load(dir.path()).unwrap().enabled);

    std::fs::remove_dir(&sock).unwrap();
    app.update(|cx| coordinator.update(cx, |c, cx| c.set_enabled(true, cx).unwrap()));
    app.update(|cx| {
        let c = coordinator.read(cx);
        assert!(c.snapshot().enabled);
        assert!(c.has_broker());
    });
}

/// A test app with no window: the catalog (seeded in `dir`) and the coordinator, with a Grant on
/// each of `granted`.
struct NoWindow {
    app: TestApp,
    coordinator: Entity<AgentCoordinator>,
    decisions: Entity<DecisionCenter>,
    /// How many times the catalog said its list changed.
    heard: Rc<Cell<usize>>,
}

impl NoWindow {
    fn new(dir: &Path, saved: &[Connection], granted: &[&str]) -> Self {
        let mut app = TestApp::new();
        let heard = Rc::new(Cell::new(0));
        let (coordinator, decisions) = app.update(|cx| {
            let catalog = SavedConnections::install_seeded(dir, saved, cx);
            let count = Rc::clone(&heard);
            cx.subscribe(&catalog, move |_, _: &CatalogChanged, _| {
                count.set(count.get() + 1);
            })
            .detach();
            let decisions = DecisionCenter::install(cx);
            let coordinator = AgentCoordinator::install_for_test(
                dir.to_path_buf(),
                None,
                decisions.clone(),
                Arc::new(DummyAttention),
                false,
                cx,
            );
            coordinator.update(cx, |c, cx| {
                for name in granted {
                    let conn = saved.iter().find(|c| c.name == *name).unwrap();
                    c.record_grant(name, GrantFingerprint::for_connection(conn, saved), cx);
                }
            });
            (coordinator, decisions)
        });
        Self {
            app,
            coordinator,
            decisions,
            heard,
        }
    }

    /// The catalog's change notifications so far.
    fn catalog_changes(&self) -> usize {
        self.heard.get()
    }

    /// Changes the catalog the way a caller does, then lets the notification arrive.
    fn edit<R>(
        &mut self,
        f: impl FnOnce(&mut SavedConnections, &mut Context<SavedConnections>) -> R,
    ) -> R {
        let out = self
            .app
            .update(|cx| SavedConnections::global(cx).update(cx, f));
        self.app.run_until_parked();
        out
    }

    fn granted(&self) -> Vec<String> {
        self.app.read(|cx| {
            let grants = self.coordinator.read(cx).snapshot().grants;
            grants.into_iter().map(|g| g.host).collect()
        })
    }
}

fn jumping_through(name: &str, bastion: &str) -> Connection {
    Connection {
        proxy_jump: bastion.into(),
        ..conn(name)
    }
}

#[test]
fn a_grant_is_revoked_when_its_host_is_edited_in_the_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = NoWindow::new(
        dir.path(),
        &[conn("alpha"), conn("beta")],
        &["alpha", "beta"],
    );

    let mut edited = conn("alpha");
    edited.host = "10.0.0.99".into();
    t.edit(|s, cx| s.save(Some(0), edited, Origin::Local, cx).unwrap());

    assert_eq!(t.granted(), ["beta"]);
}

#[test]
fn a_grant_follows_the_fingerprint_when_its_host_is_dragged_to_another_group() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = NoWindow::new(
        dir.path(),
        &[conn("alpha"), conn("beta")],
        &["alpha", "beta"],
    );

    t.edit(|s, cx| s.move_to(0, &Spot::EndOf(Some("prod".into())), cx).unwrap());

    assert_eq!(t.catalog_changes(), 1, "the catalog said the list changed");
    // The fingerprint (#63) has no group in it: where a Host is listed does not revoke.
    assert_eq!(t.granted(), ["alpha", "beta"]);
}

#[test]
fn a_grant_is_revoked_when_an_import_changes_the_host_it_jumps_through() {
    let dir = tempfile::tempdir().unwrap();
    let saved = [jumping_through("alpha", "bastion"), conn("beta")];
    let mut t = NoWindow::new(dir.path(), &saved, &["alpha", "beta"]);

    t.edit(|s, cx| s.import(vec![conn("bastion")], Origin::Local, cx).unwrap());

    assert_eq!(t.granted(), ["beta"]);
}

#[test]
fn a_grant_is_revoked_when_undo_or_redo_changes_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = NoWindow::new(dir.path(), &[conn("alpha"), conn("beta")], &[]);
    let mut edited = conn("alpha");
    edited.host = "10.0.0.99".into();
    t.edit(|s, cx| s.save(Some(0), edited, Origin::Local, cx).unwrap());
    let grant = |t: &mut NoWindow, name: &str| {
        let saved = t
            .app
            .read(|cx| SavedConnections::global(cx).read(cx).list().to_vec());
        let conn = saved.iter().find(|c| c.name == name).unwrap().clone();
        t.app.update(|cx| {
            t.coordinator.update(cx, |c, cx| {
                c.record_grant(name, GrantFingerprint::for_connection(&conn, &saved), cx);
            });
        });
    };

    grant(&mut t, "alpha");
    grant(&mut t, "beta");
    t.edit(|s, cx| s.undo(cx).unwrap().unwrap());
    assert_eq!(t.granted(), ["beta"], "undo of the edit");

    grant(&mut t, "alpha");
    t.edit(|s, cx| s.redo(cx).unwrap().unwrap());
    assert_eq!(t.granted(), ["beta"], "redo of the edit");
}

#[test]
fn a_grant_is_revoked_when_a_reload_after_a_sync_changes_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = NoWindow::new(
        dir.path(),
        &[conn("alpha"), conn("beta")],
        &["alpha", "beta"],
    );

    let mut synced = conn("alpha");
    synced.port = 2222;
    crate::connections::save(dir.path(), &[synced, conn("beta")]).unwrap();
    t.edit(|s, cx| s.reload(cx));

    assert_eq!(t.granted(), ["beta"]);
}

#[test]
fn deleting_a_host_cancels_its_pending_decision_and_its_grant() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = NoWindow::new(dir.path(), &[conn("alpha"), conn("beta")], &["alpha"]);
    t.app.update(|cx| {
        t.decisions.update(cx, |d, cx| {
            let _ = d.enqueue_agent_approval(
                "alpha".into(),
                DecisionPrompt::new("Run uptime?", Vec::new()),
                Some(Duration::from_secs(60)),
                cx,
            );
        });
    });
    assert!(t.app.read(|cx| !t.decisions.read(cx).is_empty()));

    t.edit(|s, cx| s.remove(0, cx).unwrap().unwrap());

    assert!(t.granted().is_empty());
    assert!(t.app.read(|cx| t.decisions.read(cx).is_empty()));
}

#[test]
fn list_hosts_shows_the_catalog_as_it_is_now_with_no_window_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = NoWindow::new(dir.path(), &[conn("alpha")], &[]);
    t.edit(|s, cx| s.save(None, conn("late"), Origin::Local, cx).unwrap());

    let hosts = t
        .app
        .read(|cx| t.coordinator.read(cx).broker_snapshot(cx).connections);

    let names: Vec<&str> = hosts.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["alpha", "late"]);
}
