use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use super::app::{App, Screen};
use super::draw::{selectable_list, text_box};

pub fn draw(app: &App, frame: &mut Frame, area: Rect) {
    let topics = &app.snapshot.shared_topics;
    let [top, bottom] = Layout::vertical([Constraint::Length(topics.len().max(1) as u16 + 2), Constraint::Min(3)]).areas(area);
    selectable_list(frame, top, "Shared topics", topics.clone(), Some(app.cursor(Screen::Sharing)), "No topics shared: nothing leaves this machine.");
    let mut lines = Vec::new();
    for agent in &app.snapshot.agents {
        lines.push(format!("{}: {} waiting", agent.name, agent.waiting));
        lines.push(format!("  allowed paths:    {}", list_or_none(&agent.allowed_paths)));
        lines.push(format!("  allowed commands: {}", list_or_none(&agent.allowed_commands)));
    }
    if lines.is_empty() {
        lines.push("No agents configured.".to_string());
    }
    text_box(frame, bottom, "What agents may do in a turn that items started (edit config.json to change)", lines, 0);
}

fn list_or_none(entries: &[String]) -> String {
    if entries.is_empty() { "none".to_string() } else { entries.join(", ") }
}
