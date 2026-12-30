pub fn redact(s: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)((?:bearer|api[_-]?key|password|secret|access[_-]?token|authorization|token)["'\s:=]+)(?:bearer )?[^\s,"'}]+|\b(?:sk-|ghp_|github_pat_)[\w-]{12,}"#).unwrap()
    });
    SECRET
        .replace_all(
            &preview_multiline(s, 65536),
            |caps: &regex::Captures<'_>| {
                let prefix = caps.get(1).map_or("", |m| m.as_str());
                format!("{prefix}{}", tr!("[redacted]"))
            },
        )
        .into_owned()
}

fn preview_multiline(s: &str, max: usize) -> String {
    if s.len() > max {
        tr!("{}\n… (truncated)", &s[..s.floor_char_boundary(max)])
    } else {
        s.to_owned()
    }
}
