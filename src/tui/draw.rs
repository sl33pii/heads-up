use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, List, ListState, Paragraph, Wrap};

use super::app::{App, Dialog, SCREENS, Screen};
use super::data::span;
use super::{conflicts, items, machines, sharing};

const SELECTED: Style = Style::new().add_modifier(Modifier::REVERSED);

impl App {
    pub fn draw(&self, frame: &mut Frame) {
        let [tabs, node, body, message, keys] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(3), Constraint::Length(1), Constraint::Length(1)])
                .areas(frame.area());
        frame.render_widget(self.tabs_line(), tabs);
        frame.render_widget(self.node_line(), node);
        match self.screen {
            Screen::Machines => machines::draw(self, frame, body),
            Screen::Items => items::draw(self, frame, body),
            Screen::Conflicts => conflicts::draw(self, frame, body),
            Screen::Sharing => sharing::draw(self, frame, body),
        }
        frame.render_widget(Paragraph::new(self.message.clone().unwrap_or_default()), message);
        frame.render_widget(Paragraph::new(self.key_help()).style(Style::new().add_modifier(Modifier::DIM)), keys);
        if let Some(dialog) = &self.dialog {
            draw_dialog(dialog, frame);
        }
    }

    fn tabs_line(&self) -> Line<'static> {
        let mut spans = Vec::new();
        for (number, screen) in SCREENS.iter().enumerate() {
            let style = if *screen == self.screen { SELECTED } else { Style::new() };
            spans.push(ratatui::text::Span::styled(format!(" {} {} ", number + 1, screen.title()), style));
        }
        Line::from(spans)
    }

    fn node_line(&self) -> String {
        let snapshot = &self.snapshot;
        let who = format!("{} ({})", snapshot.own_name, &snapshot.own_id[..8]);
        let node = &snapshot.node;
        if !node.running {
            return format!("{who}: node not running; device states are from its last run");
        }
        let pid = node.pid.map_or(String::new(), |pid| format!("pid {pid}"));
        let listening = node.listening.as_deref().map_or(String::new(), |addr| format!(", listening on {addr}"));
        format!("{who}: node running ({pid}{listening})")
    }

    fn key_help(&self) -> &'static str {
        if let Some(dialog) = &self.dialog {
            return match dialog {
                Dialog::ConfirmRetract { .. } | Dialog::ConfirmRemoveTopic { .. } | Dialog::ConfirmRevoke { .. } => "y or Enter confirm   n or Esc cancel",
                _ => "Enter confirm   Esc cancel",
            };
        }
        match (self.screen, self.item_open, self.conflict_open) {
            (Screen::Machines, ..) => "Tab/1-4 screens   Up/Down move   a approve an unpaired device   x revoke a paired machine   q quit",
            (Screen::Items, true, _) => "Up/Down PageUp/PageDown scroll   Esc back   q quit",
            (Screen::Items, ..) => "Tab/1-4 screens   Up/Down move   Enter open an item   q quit",
            (Screen::Conflicts, _, true) => "Up/Down move   Enter pick this side   t type a new value   r retract   Esc back",
            (Screen::Conflicts, ..) => "Tab/1-4 screens   Up/Down move   Enter show sides   t type a value   r retract   q quit",
            (Screen::Sharing, ..) => "Tab/1-4 screens   Up/Down move   a add a topic   d remove the selected topic   q quit",
        }
    }
}

pub fn selectable_list(frame: &mut Frame, area: Rect, title: &str, rows: Vec<String>, selected: Option<usize>, empty: &str) {
    let block = Block::bordered().title(title.to_string());
    if rows.is_empty() {
        frame.render_widget(Paragraph::new(empty.to_string()).block(block), area);
        return;
    }
    let mut state = ListState::default().with_selected(selected);
    frame.render_stateful_widget(List::new(rows).block(block).highlight_style(SELECTED), area, &mut state);
}

pub fn text_box(frame: &mut Frame, area: Rect, title: &str, lines: Vec<String>, scroll: usize) {
    let lines: Vec<Line> = lines.into_iter().map(Line::from).collect();
    let text = Paragraph::new(lines).block(Block::bordered().title(title.to_string())).wrap(Wrap { trim: false });
    frame.render_widget(text.scroll((scroll.try_into().unwrap_or(u16::MAX), 0)), area);
}

pub fn ago(since_ms: Option<u64>, now_ms: u64) -> String {
    since_ms.map_or_else(|| "-".to_string(), |since| format!("{} ago", span(since, now_ms)))
}

pub fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

fn draw_dialog(dialog: &Dialog, frame: &mut Frame) {
    let (title, lines) = match dialog {
        Dialog::Approve { id, name } => (
            "Approve this device",
            vec![
                "Compare this id with the output of `heads-up id` on that machine.".to_string(),
                "Approve it only if they match exactly.".to_string(),
                id.clone(),
                format!("Name (one word, optional): {name}_"),
            ],
        ),
        Dialog::TypeValue { key, text } => ("Type a new value", vec![format!("This replaces every side of {key}."), format!("Value: {text}_")]),
        Dialog::ConfirmRetract { key } => ("Retract", vec![format!("Retract {key}: every side is replaced by nothing."), "Retract it?".to_string()]),
        Dialog::AddTopic { text } => ("Share a topic", vec!["Items on this topic can leave this machine.".to_string(), format!("Topic: {text}_")]),
        Dialog::ConfirmRemoveTopic { topic } => ("Stop sharing", vec![format!("Stop sharing {topic}?")]),
        Dialog::ConfirmRevoke { id, name } => (
            "Revoke",
            vec![
                format!("Revoke {name}?"),
                id.clone(),
                "This machine stops exchanging items with it at once, and deletes everything it sent. Values it replaced become current again.".to_string(),
            ],
        ),
    };
    let area = frame.area();
    let width = 72.min(area.width);
    let inner = usize::from(width.saturating_sub(2)).max(1);
    let rows: usize = lines.iter().map(|line| line.chars().count().div_ceil(inner).max(1)).sum();
    let spare = usize::from(rows > lines.len());
    let height = u16::try_from(rows + spare + 2).unwrap_or(u16::MAX).min(area.height);
    let dialog_area = Rect::new(area.x + (area.width - width) / 2, area.y + (area.height - height) / 2, width, height);
    frame.render_widget(Clear, dialog_area);
    text_box(frame, dialog_area, title, lines, 0);
}
