use std::io;

use crate::config::{self, When};
use crate::envelope::{self, Answer, Batch};
use crate::home::Home;
use crate::inbox;
use crate::own_id;

#[derive(Clone, Copy)]
pub enum Moment {
    Arrival,
    MidTurn,
    TurnStart,
    SessionStart,
    Asked,
}

pub fn allows(when: When, moment: Moment) -> bool {
    match when {
        When::Now => matches!(moment, Moment::Arrival | Moment::MidTurn | Moment::TurnStart | Moment::Asked),
        When::NextTurn => matches!(moment, Moment::TurnStart | Moment::SessionStart | Moment::Asked),
        When::SessionStart => matches!(moment, Moment::SessionStart | Moment::Asked),
        When::OnRequest => matches!(moment, Moment::Asked),
    }
}

pub fn moment_named(word: &str) -> io::Result<Moment> {
    match word {
        "mid-turn" => Ok(Moment::MidTurn),
        "turn-start" => Ok(Moment::TurnStart),
        "session-start" => Ok(Moment::SessionStart),
        _ => Err(io::Error::other(format!("unknown moment {word:?}: it is mid-turn, turn-start or session-start"))),
    }
}

pub fn due(home: &Home, agent: &str, reader: &str, answer: Answer, moment: Moment) -> io::Result<Option<Batch>> {
    let config = config::load(home)?;
    let settings = config::agent(&config, agent)?;
    if !allows(settings.when, moment) {
        return Ok(None);
    }
    let found = inbox::pending(home, &config, &own_id(home), agent, reader)?;
    Ok(envelope::compose(home, &config, agent, settings, answer, found))
}
