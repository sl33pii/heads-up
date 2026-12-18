use std::io::{self, Read};
use std::path::Path;
use std::process::exit;

use serde_json::Value;

use crate::config;
use crate::home::Home;

pub struct Allowed {
    pub commands: Vec<Vec<String>>,
    pub paths: Vec<String>,
}

pub fn allowed(home: &Home, agent: &str) -> Allowed {
    let agent = config::load(home).ok().and_then(|config| config.agents.get(agent).cloned());
    Allowed {
        commands: agent.as_ref().map(|agent| agent.allowed_commands.clone()).unwrap_or_default(),
        paths: agent.map(|agent| agent.allowed_paths).unwrap_or_default(),
    }
}

pub fn may_run(home: &Home, agent: &str) -> io::Result<()> {
    let mut command = String::new();
    io::stdin().read_to_string(&mut command)?;
    exit(if is_allowed_command(command.trim_end_matches('\n'), &allowed(home, agent).commands) { 0 } else { 1 })
}

pub fn may_read(home: &Home, agent: &str) -> io::Result<()> {
    let mut path = String::new();
    io::stdin().read_to_string(&mut path)?;
    exit(if is_readable(Path::new(path.trim_end_matches('\n')), &allowed(home, agent).paths) { 0 } else { 1 })
}


pub fn is_free(tool: &str, input: &Value, cwd: &Path, also_free: &[String], allowed: &Allowed) -> bool {
    if also_free.iter().any(|free| free == tool) {
        return true;
    }
    let searched = || input["path"].as_str().map_or(cwd.to_path_buf(), |path| cwd.join(path));
    match tool {
        "Bash" => input["command"].as_str().is_some_and(|command| is_allowed_command(command, &allowed.commands)),
        "Read" => input["file_path"].as_str().is_some_and(|path| is_readable(&cwd.join(path), &allowed.paths)),
        "Grep" | "Glob" => is_readable(&searched(), &allowed.paths),
        _ => false,
    }
}

pub fn is_readable(path: &Path, allowed_paths: &[String]) -> bool {
    let Ok(path) = path.canonicalize() else { return false };
    allowed_paths.iter().filter_map(|allowed| Path::new(allowed).canonicalize().ok()).any(|allowed| path.starts_with(allowed))
}

pub fn is_allowed_command(command: &str, allowed_commands: &[Vec<String>]) -> bool {
    if is_plain_publish(command) {
        return true;
    }
    let Some(words) = words_of(command) else { return false };
    allowed_commands.iter().any(|pattern| {
        pattern.len() == words.len()
            && pattern.iter().zip(&words).all(|(wanted, word)| match wanted.strip_suffix('*') {
                Some(start) => word.starts_with(start),
                None => word == wanted,
            })
    })
}

fn words_of(command: &str) -> Option<Vec<String>> {
    if !runs_one_program(command) {
        return None;
    }
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = command.trim().chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, ' ' | '\t') => words.extend(word.take()),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_with(String::new);
            }
            (None, '\\') => word.get_or_insert_with(String::new).push(chars.next()?),
            (Some('"'), '\\') => {
                let next = chars.next()?;
                let word = word.get_or_insert_with(String::new);
                if next != '"' && next != '\\' {
                    word.push('\\');
                }
                word.push(next);
            }
            (Some(open), _) if c == open => quote = None,
            _ => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    Some(words)
}

pub fn is_plain_publish(command: &str) -> bool {
    let Some(words) = words_of(command) else { return false };
    matches!(words.as_slice(), [program, verb, _, ..] if verb == "publish" && is_heads_up(program))
}

fn is_heads_up(program: &str) -> bool {
    let path = Path::new(program);
    program == "heads-up" || (path.is_absolute() && path.canonicalize().ok().is_some_and(|path| std::env::current_exe().is_ok_and(|own| own == path)))
}

fn runs_one_program(command: &str) -> bool {
    let mut quote = None;
    let mut escaped = false;
    for c in command.chars() {
        if escaped {
            if c == '\n' {
                return false;
            }
            escaped = false;
            continue;
        }
        match (quote, c) {
            (Some('\''), '\'') => quote = None,
            (Some('\''), _) => {}
            (Some('"'), '"') => quote = None,
            (Some('"'), '\\') => escaped = true,
            (Some('"'), '$' | '`') => return false,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '\\') => escaped = true,
            (None, ';' | '&' | '|' | '<' | '>' | '`' | '$' | '(' | ')' | '\n' | '*' | '?' | '[' | '{' | '~' | '#') => return false,
            (None, _) => {}
        }
    }
    quote.is_none() && !escaped
}
