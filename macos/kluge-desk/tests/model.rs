//! E26-T3: the view model, from a recorded `kluge load --json`.
use kluge_desk::draw;
use kluge_desk::model::{age_text, wait_text, Cell, View};

const LOAD: &str = include_str!("fixtures/load.json");

fn view() -> View {
    let mut view = View::default();
    view.read(Ok(LOAD));
    view
}

fn names(view: &View) -> Vec<&str> {
    view.rows.iter().map(|row| row.name.as_str()).collect()
}

#[test]
fn the_rows_are_live_first_then_the_youngest_finished() {
    assert_eq!(names(&view()), ["train", "probe", "big", "hello", "two"]);
}

#[test]
fn the_cells_are_filled_in_run_order() {
    let view = view();
    // Eight GPUs: four for train, one for probe, two held, one free.
    assert_eq!(view.total(), 8);
    assert_eq!(
        view.cells,
        [
            Cell::Busy(0),
            Cell::Busy(0),
            Cell::Busy(0),
            Cell::Busy(0),
            Cell::Busy(1),
            Cell::Held,
            Cell::Held,
            Cell::Free,
        ]
    );
    assert_eq!(view.waiting(), [(2, 8)]);
}

#[test]
fn the_gauges_are_shares_of_the_pool() {
    let view = view();
    assert!((view.busy_share() - 5.0 / 8.0).abs() < 1e-6);
    assert!((view.mine_share() - 5.0 / 8.0).abs() < 1e-6);
    assert_eq!(View::default().busy_share(), 0.0);
}

#[test]
fn a_run_keeps_its_colour_when_the_list_changes() {
    let mut view = view();
    let train = view.rows.iter().find(|row| row.name == "train").unwrap().color;
    let shorter = LOAD.replace(r#"{"across":2,"age":7260,"explain":"","for":0,"gpus":8,"name":"two","state":"succeeded"},"#, "");
    assert_ne!(shorter, LOAD);
    view.read(Ok(&shorter));
    assert_eq!(view.rows.len(), 4);
    assert_eq!(view.rows.iter().find(|row| row.name == "train").unwrap().color, train);
}

#[test]
fn the_first_row_starts_selected() {
    assert_eq!(view().selected.as_deref(), Some("train"));
}

#[test]
fn a_click_in_a_row_selects_it_and_nothing_else() {
    let mut view = view();
    view.log = "old log".to_string();
    let layout = draw::layout(&view, draw::WIDTH, draw::HEIGHT);
    let (name, rect) = layout.rows.iter().find(|(name, _)| name == "big").unwrap().clone();
    let hit = draw::row_at(&layout, rect.center_x(), rect.center_y()).map(str::to_string);
    assert_eq!(hit.as_deref(), Some("big"));
    let before = (view.rows.clone(), view.cells.clone(), view.busy, view.held);
    assert!(view.select(&name));
    assert_eq!(view.selected.as_deref(), Some("big"));
    assert_eq!(view.log, "", "the old run's log is not shown under the new one");
    assert_eq!((view.rows.clone(), view.cells.clone(), view.busy, view.held), before);
    // A click outside every row is no row.
    assert_eq!(draw::row_at(&layout, 4.0, 4.0), None);
    assert_eq!(draw::row_at(&layout, layout.pool.center_x(), layout.pool.center_y()), None);
    assert!(!view.select("no-such-run"));
}

#[test]
fn a_failed_read_keeps_the_last_picture_and_carries_the_message() {
    let mut view = view();
    let before = (view.rows.clone(), view.cells.clone());
    view.read(Err("Connection refused (os error 61)\n"));
    assert_eq!(view.error.as_deref(), Some("Connection refused (os error 61)"));
    assert_eq!((view.rows.clone(), view.cells.clone()), before);
    assert!(view.loaded);
    view.read(Ok(LOAD));
    assert_eq!(view.error, None);
}

#[test]
fn a_first_read_that_fails_is_not_loaded() {
    let mut view = View::default();
    view.read(Err("load needs a cluster"));
    assert!(!view.loaded);
    assert_eq!(view.error.as_deref(), Some("load needs a cluster"));
    view.read(Ok("not json"));
    assert!(view.error.as_deref().unwrap().starts_with("kluge load --json:"));
}

#[test]
fn the_selection_moves_when_its_run_is_gone() {
    let mut view = view();
    view.select("big");
    view.read(Ok(&LOAD.replace(r#""name":"big""#, r#""name":"bigger""#)));
    assert_eq!(view.selected.as_deref(), Some("train"));
}

#[test]
fn ages_and_waits_are_short() {
    assert_eq!(age_text(42), "42s");
    assert_eq!(age_text(760), "12m");
    assert_eq!(age_text(7260), "2h 01m");
    assert_eq!(age_text(200_000), "2d 7h");
    assert_eq!(wait_text(0.0), "now");
    assert_eq!(wait_text(0.51), "in 31m");
    assert_eq!(wait_text(2.51), "in 2h 31m");
}

/// E24-T16: a name may repeat. The number tells the runs apart.
#[test]
fn two_runs_with_one_name_are_two_rows() {
    let mut view = View::default();
    view.read(Ok(r#"{"pool":[],"cluster":{},"mine":{},
        "runs":[{"number":7,"name":"train","state":"running","gpus":4},{"number":8,"name":"train","state":"pending","gpus":4}],
        "waits":[{"name":"train","number":8,"startHours":0.5,"completionHours":1.5},{"name":"train","number":7,"startHours":0.0,"completionHours":0.5}]}"#));
    assert_eq!(view.rows[0].completion_hours, Some(0.5));
    assert_eq!(view.rows[1].start_hours, Some(0.5));
    assert_ne!(view.rows[0].color, view.rows[1].color);
    assert!(view.select("8"));
    assert_eq!(view.selected_row().unwrap().state, "pending");
}

/// E27-T2: a run the caller may not read has no name to show.
#[test]
fn a_run_with_no_name_is_private() {
    let mut view = View::default();
    view.read(Ok(r#"{"pool":[],"runs":[{"number":7,"name":"","state":"running","gpus":4}]}"#));
    assert_eq!(view.rows[0].title(), "private");
    assert_eq!(view.selected.as_deref(), Some("7"));
}
