//! The watcher's rule: no timer, so no file read, while automatic sync is off or has nowhere to
//! sync to. Time is gpui's test clock, so nothing waits for real.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{AppContext as _, Context, TestAppContext};

use super::*;

/// The window's part: it owns a watcher and counts what the watcher found.
struct Probe {
    watcher: Watcher,
    looks: usize,
}

fn snapshot() -> Snapshot {
    Snapshot {
        local: "files".into(),
        last: None,
    }
}

/// A probe whose files are read `reads` times, and the entity holding it.
fn probe(cx: &mut TestAppContext) -> (gpui::Entity<Probe>, Arc<AtomicUsize>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let entity = cx.new(|_| Probe {
        watcher: Watcher::default(),
        looks: 0,
    });
    (entity, reads)
}

/// Sets the watcher as the window would after a settings change.
fn set(
    probe: &gpui::Entity<Probe>,
    reads: &Arc<AtomicUsize>,
    wanted: bool,
    cx: &mut TestAppContext,
) {
    let reads = Arc::clone(reads);
    probe.update(cx, |p, cx: &mut Context<Probe>| {
        p.watcher.set(
            wanted,
            move || {
                reads.fetch_add(1, Ordering::SeqCst);
                Some(snapshot())
            },
            |p: &mut Probe, _, _| p.looks += 1,
            cx,
        );
    });
}

fn pass(cx: &mut TestAppContext, polls: u32) {
    for _ in 0..polls {
        cx.executor().advance_clock(POLL);
        cx.run_until_parked();
    }
}

#[test]
fn the_watcher_runs_only_with_automatic_sync_on_and_somewhere_to_sync_to() {
    let asked = |has: bool| move || has;
    assert!(wanted(true, true, asked(false)), "a remote is enough");
    assert!(wanted(true, false, asked(true)), "so is an earlier sync");
    assert!(!wanted(true, false, asked(false)), "nowhere to sync to");
    assert!(!wanted(false, true, asked(true)), "automatic sync is off");
    assert!(!wanted(false, false, asked(false)));
}

#[test]
fn the_earlier_sync_is_looked_for_only_when_it_can_decide() {
    let looked = std::cell::Cell::new(0);
    let asked = || {
        looked.set(looked.get() + 1);
        true
    };
    assert!(!wanted(false, true, asked), "off");
    assert!(wanted(true, true, asked), "a remote decides");
    assert_eq!(looked.get(), 0, "no file was read for either");
    assert!(wanted(true, false, asked));
    assert_eq!(looked.get(), 1, "read once, to find the earlier sync");
}

#[gpui::test]
fn with_automatic_sync_off_no_file_is_read_on_a_timer(cx: &mut TestAppContext) {
    let (probe, reads) = probe(cx);
    set(&probe, &reads, false, cx);
    pass(cx, 30);
    assert_eq!(reads.load(Ordering::SeqCst), 0);
}

#[gpui::test]
fn turning_automatic_sync_on_starts_the_watcher_and_off_stops_it(cx: &mut TestAppContext) {
    let (probe, reads) = probe(cx);
    set(&probe, &reads, true, cx);
    pass(cx, 3);
    assert_eq!(reads.load(Ordering::SeqCst), 3, "one read per poll");
    assert_eq!(probe.read_with(cx, |p, _| p.looks), 3);

    set(&probe, &reads, false, cx);
    pass(cx, 10);
    assert_eq!(
        reads.load(Ordering::SeqCst),
        3,
        "stopped: nothing more read"
    );

    set(&probe, &reads, true, cx);
    pass(cx, 2);
    assert_eq!(reads.load(Ordering::SeqCst), 5, "started again, same app");
}
