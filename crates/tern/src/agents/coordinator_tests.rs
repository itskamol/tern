#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods
)]

use std::time::Instant;

use gpui::TestApp;
use tokio::io::BufReader;

use super::*;
use crate::agents::protocol::{
    BoundedLineReader, BrokerMessage, BrokerRequest, BrokerResult, ListHostsResponse,
    MAX_FRAME_BYTES, write_json_line,
};
use crate::platform::SshRuntime;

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
        AgentCoordinator::install_for_test(
            dir.path().to_path_buf(),
            None,
            vec![conn("staging"), conn("prod")],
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

    // Deleting a Saved connection via on_connections_changed prunes its Grant immediately.
    app.update(|cx| {
        coordinator.update(cx, |c, cx| {
            let fp = GrantFingerprint::for_connection(&c.connections[0], &c.connections);
            c.record_grant("staging", fp, cx);
            assert_eq!(c.snapshot().grants.len(), 1);
            c.on_connections_changed(&[conn("prod")], cx);
            assert!(c.snapshot().grants.is_empty());
        });
    });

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
        AgentCoordinator::install_for_test(
            dir.path().to_path_buf(),
            None,
            vec![conn("staging")],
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
