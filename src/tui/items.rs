use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::app::{App, Screen};
use super::data::ItemRow;
use super::draw::{selectable_list, text_box};

pub fn draw(app: &App, frame: &mut Frame, area: Rect) {
    let cursor = app.cursor(Screen::Items);
    if app.item_open {
        let [width, height] = [area.width, area.height].map(|side| usize::from(side.saturating_sub(2)).max(1));
        let rows: Vec<String> = detail(&app.snapshot.items[cursor]).iter().flat_map(|line| wrap(line, width)).collect();
        app.scroll_limit.set(rows.len().saturating_sub(height));
        text_box(frame, area, "Item", rows, app.scroll.min(app.scroll_limit.get()));
        return;
    }
    let rows = app
        .snapshot
        .items
        .iter()
        .map(|row| {
            let item = &row.entry.item;
            let first_line = item.text.as_deref().unwrap_or("(retracted)").lines().next().unwrap_or_default();
            format!(
                "{} {:<8} {:<20} {:<10} {:<7} {:<10} {}{}",
                item.stated_at.replace('T', " ").trim_end_matches('Z'),
                row.machine,
                item.by,
                item.topic,
                format!("{:?}", item.kind).to_lowercase(),
                row.entry.reference(),
                first_line,
                if row.replaced { "  [replaced]" } else { "" }
            )
        })
        .collect();
    selectable_list(frame, area, "Items, newest first", rows, Some(cursor), "No items yet.");
}

fn wrap(line: &str, width: usize) -> Vec<String> {
    let mut rows = vec![String::new()];
    let mut used = 0;
    for word in line.split_inclusive(' ') {
        let whole = Line::raw(word).width();
        if used + whole > width && used > 0 {
            rows.push(String::new());
            used = 0;
        }
        for letter in word.chars() {
            let wide = Line::raw(letter.to_string()).width();
            if used + wide > width && used > 0 {
                rows.push(String::new());
                used = 0;
            }
            rows.last_mut().unwrap().push(letter);
            used += wide;
        }
    }
    rows
}

fn detail(row: &ItemRow) -> Vec<String> {
    let item = &row.entry.item;
    let mut lines = vec![
        format!("From:      {} ({})", row.machine, row.entry.from),
        format!("Reference: {}", row.entry.reference()),
        format!("Stated at: {}", item.stated_at),
        format!("By:        {}", item.by),
        format!("Topic:     {}", item.topic),
        format!("Kind:      {:?}{}", item.kind, if item.decision { " (owner decision)" } else { "" }),
    ];
    lines.extend(item.key.iter().map(|key| format!("Key:       {key}")));
    lines.extend(item.in_reply_to.iter().map(|answered| format!("Replies to: {answered}")));
    if !item.replaces.is_empty() {
        let replaced: Vec<String> = item.replaces.iter().map(|reference| reference.to_string()).collect();
        lines.push(format!("Replaces:  {}", replaced.join(", ")));
    }
    if row.replaced {
        lines.push("This item has been replaced by a newer one.".to_string());
    }
    lines.push(String::new());
    lines.extend(item.text.as_deref().unwrap_or("(retracted)").lines().map(|line| line.replace('\t', "    ")));
    lines
}
