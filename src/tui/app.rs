use std::cell::Cell;
use std::io;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::data::{self, Snapshot};
use crate::decide::{self, Choice};
use crate::home::Home;
use crate::{peers, topics};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Machines,
    Items,
    Conflicts,
    Sharing,
}

pub const SCREENS: [Screen; 4] = [Screen::Machines, Screen::Items, Screen::Conflicts, Screen::Sharing];

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Machines => "Machines",
            Screen::Items => "Items",
            Screen::Conflicts => "Conflicts",
            Screen::Sharing => "Sharing",
        }
    }

    fn index(self) -> usize {
        SCREENS.iter().position(|screen| *screen == self).unwrap()
    }
}

pub enum Action {
    Continue,
    Quit,
}

pub enum Dialog {
    Approve { id: String, name: String },
    TypeValue { key: String, text: String },
    ConfirmRetract { key: String },
    AddTopic { text: String },
    ConfirmRemoveTopic { topic: String },
    ConfirmRevoke { id: String, name: String },
}

pub struct App {
    home: Home,
    pub snapshot: Snapshot,
    pub screen: Screen,
    pub cursors: [usize; 4],
    pub item_open: bool,
    pub conflict_open: bool,
    pub side: usize,
    pub scroll: usize,
    pub scroll_limit: Cell<usize>,
    pub dialog: Option<Dialog>,
    pub message: Option<String>,
}

impl App {
    pub fn new(home: &Home) -> io::Result<App> {
        Ok(App {
            home: home.clone(),
            snapshot: data::load(home)?,
            screen: Screen::Machines,
            cursors: [0; 4],
            item_open: false,
            conflict_open: false,
            side: 0,
            scroll: 0,
            scroll_limit: Cell::new(0),
            dialog: None,
            message: None,
        })
    }

    pub fn cursor(&self, screen: Screen) -> usize {
        self.cursors[screen.index()]
    }

    pub fn reload(&mut self) {
        let selected = SCREENS.map(|screen| self.row_ids(screen).into_iter().nth(self.cursor(screen)));
        let side = self.side_ids().into_iter().nth(self.side);
        match data::load(&self.home) {
            Ok(snapshot) => self.snapshot = snapshot,
            Err(error) => self.message = Some(format!("error: {error}")),
        }
        for (screen, selected) in SCREENS.into_iter().zip(selected) {
            let ids = self.row_ids(screen);
            let found = ids.iter().position(|id| Some(id) == selected.as_ref());
            if found.is_none() {
                match screen {
                    Screen::Items => self.item_open = false,
                    Screen::Conflicts => self.conflict_open = false,
                    _ => {}
                }
            }
            self.cursors[screen.index()] = found.unwrap_or(self.cursor(screen).min(ids.len().saturating_sub(1)));
        }
        let sides = self.side_ids();
        self.side = sides.iter().position(|id| Some(id) == side.as_ref()).unwrap_or(self.side.min(sides.len().saturating_sub(1)));
    }

    fn row_ids(&self, screen: Screen) -> Vec<String> {
        let snapshot = &self.snapshot;
        match screen {
            Screen::Machines => {
                let paired = snapshot.machines.iter().map(|machine| machine.id.clone());
                paired.chain(snapshot.unpaired.iter().map(|device| device.id.clone())).collect()
            }
            Screen::Items => snapshot.items.iter().map(|row| row.entry.reference().to_string()).collect(),
            Screen::Conflicts => snapshot.conflicts.iter().map(|conflict| conflict.key.clone()).collect(),
            Screen::Sharing => snapshot.shared_topics.clone(),
        }
    }

    fn side_ids(&self) -> Vec<String> {
        let conflict = self.snapshot.conflicts.get(self.cursor(Screen::Conflicts));
        conflict.map_or_else(Vec::new, |conflict| conflict.sides.iter().map(|side| side.reference.clone()).collect())
    }

    pub fn handle(&mut self, key: KeyEvent) -> Action {
        let action = self.dispatch(key);
        self.reload();
        action
    }

    fn dispatch(&mut self, key: KeyEvent) -> Action {
        if let Some(dialog) = self.dialog.take() {
            self.handle_dialog(dialog, key);
            return Action::Continue;
        }
        self.message = None;
        match key.code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Tab => self.show(SCREENS[(self.screen.index() + 1) % SCREENS.len()]),
            KeyCode::BackTab => self.show(SCREENS[(self.screen.index() + SCREENS.len() - 1) % SCREENS.len()]),
            KeyCode::Char(digit @ '1'..='4') => self.show(SCREENS[digit as usize - '1' as usize]),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::PageUp if self.item_open => self.move_cursor(-10),
            KeyCode::PageDown if self.item_open => self.move_cursor(10),
            KeyCode::Esc => {
                self.item_open = false;
                self.conflict_open = false;
            }
            KeyCode::Enter => self.enter(),
            KeyCode::Char(letter) => self.screen_key(letter),
            _ => {}
        }
        Action::Continue
    }

    fn show(&mut self, screen: Screen) {
        self.screen = screen;
        self.item_open = false;
        self.conflict_open = false;
    }

    fn move_cursor(&mut self, step: isize) {
        let open_conflict = self.screen == Screen::Conflicts && self.conflict_open;
        let len = if self.item_open {
            self.scroll_limit.get() + 1
        } else if open_conflict {
            self.side_ids().len()
        } else {
            self.row_ids(self.screen).len()
        };
        let cursor = if self.item_open {
            &mut self.scroll
        } else if open_conflict {
            &mut self.side
        } else {
            &mut self.cursors[self.screen.index()]
        };
        *cursor = cursor.saturating_add_signed(step).min(len.saturating_sub(1));
    }

    fn enter(&mut self) {
        match self.screen {
            Screen::Items if !self.item_open && !self.snapshot.items.is_empty() => {
                self.item_open = true;
                self.scroll = 0;
            }
            Screen::Conflicts if self.conflict_open => self.pick_side(),
            Screen::Conflicts if !self.snapshot.conflicts.is_empty() => {
                self.conflict_open = true;
                self.side = 0;
            }
            _ => {}
        }
    }

    fn screen_key(&mut self, letter: char) {
        match (self.screen, letter) {
            (Screen::Machines, 'a') => {
                let row = self.cursor(Screen::Machines).checked_sub(self.snapshot.machines.len());
                if let Some(device) = row.and_then(|row| self.snapshot.unpaired.get(row)) {
                    self.dialog = Some(Dialog::Approve { id: device.id.clone(), name: String::new() });
                }
            }
            (Screen::Machines, 'x') => {
                if let Some(machine) = self.snapshot.machines.get(self.cursor(Screen::Machines)) {
                    self.dialog = Some(Dialog::ConfirmRevoke { id: machine.id.clone(), name: machine.name.clone() });
                }
            }
            (Screen::Conflicts, 't') => {
                if let Some(conflict) = self.snapshot.conflicts.get(self.cursor(Screen::Conflicts)) {
                    self.dialog = Some(Dialog::TypeValue { key: conflict.key.clone(), text: String::new() });
                }
            }
            (Screen::Conflicts, 'r') => {
                if let Some(conflict) = self.snapshot.conflicts.get(self.cursor(Screen::Conflicts)) {
                    self.dialog = Some(Dialog::ConfirmRetract { key: conflict.key.clone() });
                }
            }
            (Screen::Sharing, 'a') => self.dialog = Some(Dialog::AddTopic { text: String::new() }),
            (Screen::Sharing, 'd') => {
                if let Some(topic) = self.snapshot.shared_topics.get(self.cursor(Screen::Sharing)) {
                    self.dialog = Some(Dialog::ConfirmRemoveTopic { topic: topic.clone() });
                }
            }
            _ => {}
        }
    }

    fn pick_side(&mut self) {
        let conflict = &self.snapshot.conflicts[self.cursor(Screen::Conflicts)];
        let (key, reference) = (conflict.key.clone(), conflict.sides[self.side].reference.clone());
        if self.decide(&key, Choice::Side(reference)) {
            self.conflict_open = false;
        }
    }

    fn decide(&mut self, key: &str, choice: Choice) -> bool {
        match decide::pick(&self.home, &self.snapshot.own_id, key, choice) {
            Ok(seq) => {
                self.message = Some(format!("decided {key}: published item {seq}"));
                true
            }
            Err(error) => {
                self.message = Some(format!("error: {error}"));
                false
            }
        }
    }

    fn handle_dialog(&mut self, mut dialog: Dialog, key: KeyEvent) {
        let typed = match &mut dialog {
            Dialog::Approve { name: text, .. } | Dialog::TypeValue { text, .. } | Dialog::AddTopic { text } => Some(text),
            Dialog::ConfirmRetract { .. } | Dialog::ConfirmRemoveTopic { .. } | Dialog::ConfirmRevoke { .. } => None,
        };
        let confirmed = match (typed, key.code) {
            (_, KeyCode::Esc) | (None, KeyCode::Char('n')) => return,
            (Some(text), KeyCode::Char(letter)) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                text.push(letter);
                false
            }
            (Some(text), KeyCode::Backspace) => {
                text.pop();
                false
            }
            (None, KeyCode::Char('y')) | (_, KeyCode::Enter) => true,
            _ => false,
        };
        if confirmed && self.confirm(&dialog) {
            return;
        }
        self.dialog = Some(dialog);
    }

    fn confirm(&mut self, dialog: &Dialog) -> bool {
        match dialog {
            Dialog::Approve { id, name } => {
                let name = Some(name.trim()).filter(|name| !name.is_empty());
                let result = peers::approve(&self.home, id, name);
                self.report(result, || format!("approved {}: it exchanges items once it approves this machine too", name.unwrap_or(&id[..8])))
            }
            Dialog::TypeValue { key, text } if text.trim().is_empty() => {
                self.message = Some(format!("error: type a value for {key}, or retract it"));
                false
            }
            Dialog::TypeValue { key, text } => {
                let decided = self.decide(key, Choice::Text(text.clone()));
                self.conflict_open &= !decided;
                decided
            }
            Dialog::ConfirmRetract { key } => {
                let decided = self.decide(key, Choice::Retract);
                self.conflict_open &= !decided;
                decided
            }
            Dialog::AddTopic { text } => {
                let topic = text.trim();
                let result = topics::share(&self.home, topic);
                self.report(result, || format!("now sharing {topic}"))
            }
            Dialog::ConfirmRemoveTopic { topic } => {
                let result = topics::unshare(&self.home, topic);
                self.report(result, || format!("stopped sharing {topic}"))
            }
            Dialog::ConfirmRevoke { id, name } => {
                let mut still_current = Vec::new();
                let result = peers::revoke(&self.home, id).map(|revoked| still_current = revoked.still_current);
                self.report(result, || match still_current.as_slice() {
                    [] => format!("revoked {name}: everything it sent is deleted here"),
                    kept => {
                        let keys: Vec<&str> = kept.iter().map(|(key, _)| key.as_str()).collect();
                        format!("revoked {name}. Still current here, taken from it: {}", keys.join(", "))
                    }
                })
            }
        }
    }

    fn report(&mut self, result: io::Result<()>, success: impl FnOnce() -> String) -> bool {
        match result {
            Ok(()) => {
                self.message = Some(success());
                true
            }
            Err(error) => {
                self.message = Some(format!("error: {error}"));
                false
            }
        }
    }
}
