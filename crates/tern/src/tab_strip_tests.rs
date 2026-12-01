use super::{Heading, TabInfo, reorder, step, tab_dots, tab_label};
use crate::indicator::Dot;

#[test]
fn a_zoomed_tab_says_so_after_its_other_panes() {
    let mut tab = info(Dot::Connected);
    tab.heading.others = 2;
    tab.zoomed = true;
    assert!(tab_label(&tab).starts_with("web, 2 more panes, zoomed"));
}

#[test]
fn a_tab_has_one_dot_per_pane_in_order_and_a_files_pane_is_idle() {
    assert_eq!(
        tab_dots([Some(Dot::Connected), Some(Dot::Closed), None]),
        [Dot::Connected, Dot::Closed, Dot::Idle]
    );
    assert_eq!(tab_dots([None]), [Dot::Idle]);
}

#[test]
fn a_dropped_pane_behind_the_focused_one_is_said_and_red() {
    let mut tab = info(Dot::Connected);
    tab.dots = vec![Dot::Connected, Dot::Closed, Dot::Closed];
    assert_eq!(tab.dot(), Dot::Connected);
    assert!(tab_label(&tab).ends_with("Connected, 2 panes disconnected"));
    tab.front = 1;
    assert_eq!(tab.dot(), Dot::Closed);
    assert!(tab_label(&tab).ends_with("Disconnected, 1 more pane disconnected"));
}

fn info(dot: Dot) -> TabInfo {
    TabInfo {
        alias: "web".into(),
        heading: Heading {
            text: "web".into(),
            others: 0,
        },
        logging: false,
        broadcast: false,
        dots: vec![dot],
        front: 0,
        zoomed: false,
        rename: None,
    }
}

#[test]
fn a_tab_is_read_as_title_then_badges_then_status() {
    assert_eq!(tab_label(&info(Dot::Idle)), "web");
    let mut tab = info(Dot::Connected);
    tab.heading.text = "deploy".into();
    assert_eq!(tab_label(&tab), "deploy, Connected");
    tab.heading.others = 2;
    assert_eq!(tab_label(&tab), "deploy, 2 more panes, Connected");
    tab.heading.others = 0;
    tab.broadcast = true;
    tab.logging = true;
    assert_eq!(tab_label(&tab), "deploy, broadcasting, logging, Connected");
}

/// Tabs named a..e, so a wrong move shows in the order and not only in an index.
fn tabs() -> Vec<&'static str> {
    vec!["a", "b", "c", "d", "e"]
}

#[test]
fn dragging_right_puts_the_tab_at_the_drop_slot() {
    let mut t = tabs();
    let active = reorder(&mut t, 4, 1, 3);
    assert_eq!(t, ["a", "c", "d", "b", "e"]);
    assert_eq!(active, 4, "e was active and did not move");
}

#[test]
fn dragging_left_puts_the_tab_at_the_drop_slot() {
    let mut t = tabs();
    let active = reorder(&mut t, 0, 3, 1);
    assert_eq!(t, ["a", "d", "b", "c", "e"]);
    assert_eq!(active, 0);
}

#[test]
fn first_and_last_slots() {
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 4, 0), 3);
    assert_eq!(t, ["e", "a", "b", "c", "d"]);
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 0, 4), 1);
    assert_eq!(t, ["b", "c", "d", "e", "a"]);
}

#[test]
fn the_active_tab_follows_its_own_drag() {
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 1, 1, 3), 3);
    assert_eq!(t[3], "b");
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 3, 3, 0), 0);
    assert_eq!(t[0], "d");
}

#[test]
fn another_tab_passing_the_active_one_shifts_it() {
    // c is active; a is dragged past it to the right.
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 0, 3), 1);
    assert_eq!(t[1], "c");
    // c is active; e is dragged past it to the left.
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 4, 1), 3);
    assert_eq!(t[3], "c");
    // Dropping exactly onto the active slot still passes it.
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 0, 2), 1);
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 4, 2), 3);
}

#[test]
fn a_move_that_does_not_cross_the_active_tab_leaves_it() {
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 4, 0, 2), 4);
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 0, 4, 2), 0);
}

#[test]
fn no_op_and_out_of_range_moves_change_nothing() {
    let mut t = tabs();
    assert_eq!(reorder(&mut t, 2, 3, 3), 2);
    assert_eq!(reorder(&mut t, 2, 9, 0), 2);
    assert_eq!(reorder(&mut t, 2, 0, 9), 2);
    assert_eq!(t, tabs());
}

#[test]
fn long_names_keep_their_distinct_end() {
    use super::middle_ellipsis;
    assert_eq!(middle_ellipsis("short", 18), "short");
    let a = middle_ellipsis("production-database-replica-01", 18);
    let b = middle_ellipsis("production-database-replica-02", 18);
    assert_ne!(a, b);
    assert_eq!(a.chars().count(), 18);
    assert!(a.ends_with("replica-01"), "{a}");
}

#[test]
fn stepping_wraps_both_ways() {
    assert_eq!(step(0, 3, 1), 1);
    assert_eq!(step(2, 3, 1), 0);
    assert_eq!(step(0, 3, -1), 2);
    assert_eq!(step(0, 0, 1), 0);
}
