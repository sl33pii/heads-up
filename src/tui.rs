mod app;
mod conflicts;
pub mod data;
mod draw;
mod items;
mod machines;
mod sharing;
#[cfg(test)]
mod tests;

use std::io;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{self, Event, KeyEventKind};

use crate::home::Home;
use app::{Action, App};

const RELOAD_EVERY: Duration = Duration::from_millis(500);

pub fn run(home: &Home) -> io::Result<()> {
    let mut app = App::new(home)?;
    let mut terminal = ratatui::init();
    let result = event_loop(&mut app, &mut terminal);
    ratatui::restore();
    result
}

fn event_loop(app: &mut App, terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
    let mut loaded = Instant::now();
    loop {
        terminal.draw(|frame| app.draw(frame))?;
        let wait = RELOAD_EVERY.saturating_sub(loaded.elapsed());
        if event::poll(wait)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && matches!(app.handle(key), Action::Quit)
        {
            return Ok(());
        }
        if loaded.elapsed() >= RELOAD_EVERY {
            app.reload();
            loaded = Instant::now();
        }
    }
}
