use ratatui::Frame;
use ratatui::layout::Rect;

use super::app::{App, Screen};
use super::draw::selectable_list;

pub fn draw(app: &App, frame: &mut Frame, area: Rect) {
    let cursor = app.cursor(Screen::Conflicts);
    if app.conflict_open {
        let conflict = &app.snapshot.conflicts[cursor];
        let rows = conflict
            .sides
            .iter()
            .map(|side| {
                let text = side.text.as_deref().unwrap_or("(retracted)").lines().next().unwrap_or_default();
                format!("{:<12} {:<8} {} ({}): {text}", side.reference, side.machine, side.by, side.stated_at)
            })
            .collect();
        let title = format!("Sides of {} on topic {}", conflict.key, conflict.topic);
        selectable_list(frame, area, &title, rows, Some(app.side), "");
        return;
    }
    let rows = app
        .snapshot
        .conflicts
        .iter()
        .map(|conflict| format!("{:<20} topic {:<10} {} sides", conflict.key, conflict.topic, conflict.sides.len()))
        .collect();
    selectable_list(frame, area, "Keys in conflict", rows, Some(cursor), "No conflicts.");
}
