use serde_json::Value;

const READING_TOOLS: [&str; 3] = ["Read", "Grep", "Glob"];

pub fn is_free(tool: &str, input: &Value, also_free: &[String]) -> bool {
    if READING_TOOLS.contains(&tool) || also_free.iter().any(|free| free == tool) {
        return true;
    }
    tool == "Bash" && input["command"].as_str().is_some_and(is_plain_publish)
}

pub fn is_plain_publish(command: &str) -> bool {
    let command = command.trim();
    command.starts_with("heads-up publish ") && runs_one_program(command)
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
