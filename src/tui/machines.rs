use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use super::app::{App, Screen};
use super::data::now_ms;
use super::draw::{ago, selectable_list, short};

pub fn draw(app: &App, frame: &mut Frame, area: Rect) {
    let paired = app.snapshot.machines.len();
    let cursor = app.cursor(Screen::Machines);
    let now = now_ms();
    let machines = app
        .snapshot
        .machines
        .iter()
        .map(|machine| {
            let mut row = format!("{:<10} {}  {:<12} {:<22} {}", machine.name, short(&machine.id), machine.state, machine.addr, ago(machine.since_ms, now));
            if machine.catching_up {
                row += "  catching up";
            }
            if machine.blocked {
                row += "  BLOCKED";
            }
            if machine.full {
                row += "  FULL";
            }
            if !machine.detail.is_empty() {
                row += &format!("  ({})", machine.detail);
            }
            row
        })
        .collect();
    let devices = app
        .snapshot
        .unpaired
        .iter()
        .map(|device| format!("{}  {:<12} {:<22} {}", device.id, device.state, device.addr, ago(device.since_ms, now)))
        .collect();
    let [top, bottom] = Layout::vertical([Constraint::Length(paired.max(1) as u16 + 2), Constraint::Min(3)]).areas(area);
    selectable_list(frame, top, "Paired machines", machines, (cursor < paired).then_some(cursor), "No paired machines. Approve a device with `heads-up approve`.");
    selectable_list(frame, bottom, "Unpaired devices seen on the network", devices, cursor.checked_sub(paired), "None.");
}
