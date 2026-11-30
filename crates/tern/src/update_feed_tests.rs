//! Asking the feed the way tern does, against a local test feed: what comes back.
use super::*;

/// Serves `body` with `status` to the next request, once; the `Feed` that points at it.
fn serve_once(status: u16, body: &'static str) -> Feed {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    Feed::custom(&url)
}

const RELEASE_021: &str =
    r#"{"tag_name":"v0.2.1","html_url":"https://github.com/x/tern/releases/tag/v0.2.1"}"#;
const RELEASE_022: &str =
    r#"{"tag_name":"v0.2.2","html_url":"https://github.com/x/tern/releases/tag/v0.2.2"}"#;

#[test]
fn a_feed_with_nothing_newer_finds_nothing() {
    let feed = serve_once(200, RELEASE_021);
    assert_eq!(fetch(&feed, "0.2.1"), Ok(None));
}

#[test]
fn a_feed_with_a_newer_release_names_it() {
    let feed = serve_once(200, RELEASE_022);
    let found = fetch(&feed, "0.2.1").unwrap().unwrap();
    assert_eq!(found.version, "0.2.2");
    assert_eq!(found.url, "https://github.com/x/tern/releases/tag/v0.2.2");
}

#[test]
fn a_feed_that_is_not_there_fails_as_unreachable() {
    // A port nothing listens on: bind, note the port, drop.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let feed = Feed::custom(&format!("http://127.0.0.1:{port}"));
    assert_eq!(fetch(&feed, "0.2.1"), Err(Trouble::Unreachable));
}

#[test]
fn a_feed_that_answers_badly_fails_with_the_reason() {
    assert_eq!(
        fetch(&serve_once(503, "{}"), "0.2.1"),
        Err(Trouble::Status(503))
    );
    assert_eq!(
        fetch(&serve_once(200, "<html>"), "0.2.1"),
        Err(Trouble::Malformed)
    );
}
