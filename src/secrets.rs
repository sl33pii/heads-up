pub fn looks_like_a_secret(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if lower.contains("-----begin") && lower.contains("private key") {
        return Some("a private key");
    }
    if lower.contains("authorization: bearer") || assigned_names(text).any(names_a_credential) {
        return Some("a credential assignment");
    }
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || "_-+/=".contains(c))) {
        let looks_like_key = [("AKIA", 16), ("ghp_", 30), ("github_pat_", 30), ("xoxb-", 20), ("xoxp-", 20), ("sk-", 20)]
            .iter()
            .any(|(prefix, rest)| word.starts_with(prefix) && word.len() >= prefix.len() + rest);
        if looks_like_key {
            return Some("an access key");
        }
        if looks_random(word) {
            return Some("a random-looking string, which may be a key or an encoded file");
        }
    }
    None
}

fn assigned_names(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices(['=', ':']).filter_map(|(at, _)| {
        if text[at..].starts_with("://") || text[at + 1..].starts_with('=') {
            return None;
        }
        let before = text[..at].trim_end_matches([' ', '"', '\'']);
        before.rsplit(|c: char| !(c.is_ascii_alphanumeric() || "_-.".contains(c))).next()
    })
}

fn names_a_credential(name: &str) -> bool {
    let joined: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    ["secret", "password", "passwd", "token", "apikey", "accesskey", "privatekey", "credential", "credentials"]
        .iter()
        .any(|ending| joined.ends_with(ending))
}

fn looks_random(word: &str) -> bool {
    let word = word.trim_end_matches('=');
    word.len() >= 32
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
        && word.chars().any(|c| c.is_ascii_digit())
}
