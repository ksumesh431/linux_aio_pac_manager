//! Desktop entry parsing and primary-entry selection shared by package
//! inspectors and host-installed package discovery.

use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopFile {
    pub path: String,
    pub name: Option<String>,
    pub command: Vec<String>,
    pub mime_types: Vec<String>,
    pub url_handler: bool,
}

/// Parse a `.desktop` file and return its `Exec=` command and metadata.
pub fn parse(path: &str, text: &str) -> Option<DesktopFile> {
    let mut in_entry = false;
    let mut name = None;
    let mut exec = None;
    let mut hidden = false;
    let mut no_display = false;
    let mut entry_type = None;
    let mut mime_types = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" if name.is_none() => name = Some(value.to_owned()),
            "Exec" if exec.is_none() => exec = Some(value.to_owned()),
            "Type" if entry_type.is_none() => entry_type = Some(value.to_owned()),
            "MimeType" => {
                for item in value.split(';') {
                    let item = item.trim();
                    if !item.is_empty() && !mime_types.iter().any(|known| known == item) {
                        mime_types.push(item.to_owned());
                    }
                }
            }
            "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    if hidden || no_display {
        return None;
    }
    if entry_type.as_deref().is_some_and(|value| value != "Application") {
        return None;
    }
    let command = parse_exec(&exec?)?;
    let lower_path = path.to_ascii_lowercase();
    let url_handler = lower_path.contains("url-handler")
        || lower_path.contains("urlhandler")
        || lower_path.contains("url_handler")
        || command.iter().any(|part| part == "--open-url");
    Some(DesktopFile {
        path: path.to_owned(),
        name,
        command,
        mime_types,
        url_handler,
    })
}

/// Parse an `Exec=` value, handling quotes and removing desktop field codes.
pub fn parse_exec(text: &str) -> Option<Vec<String>> {
    let mut raw = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut has_token = false;
    for ch in text.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            has_token = true;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
                has_token = true;
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == '\\' {
                    escaped = true;
                } else {
                    current.push(ch);
                }
                has_token = true;
            }
            Some(_) => {}
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    has_token = true;
                }
                '\\' => {
                    escaped = true;
                    has_token = true;
                }
                ch if ch.is_whitespace() => {
                    if has_token {
                        raw.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                }
                ch => {
                    current.push(ch);
                    has_token = true;
                }
            },
        }
    }
    if has_token {
        raw.push(current);
    }
    let command: Vec<String> = raw.into_iter().filter_map(|token| strip_field_codes(&token)).collect();
    (!command.is_empty()).then_some(command)
}

fn strip_field_codes(token: &str) -> Option<String> {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm') => {}
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Pick the primary application entry instead of URL/scheme handlers.
pub fn choose(files: Vec<DesktopFile>, package: &str) -> Option<DesktopFile> {
    let package = package.to_ascii_lowercase();
    let mut best: Option<(i32, DesktopFile)> = None;
    let mut seen = BTreeSet::new();
    for file in files {
        if file.url_handler || file.command.is_empty() || !seen.insert(file.path.clone()) {
            continue;
        }
        let filename = file.path.rsplit('/').next().unwrap_or(&file.path).to_ascii_lowercase();
        let mut score = 0;
        if !package.is_empty() {
            if filename == format!("{package}.desktop") {
                score += 100;
            } else if filename.contains(&package) {
                score += 50;
            }
            if file
                .name
                .as_deref()
                .is_some_and(|name| name.to_ascii_lowercase().contains(&package))
            {
                score += 10;
            }
        }
        if file
            .mime_types
            .iter()
            .any(|mime| !mime.starts_with("x-scheme-handler/"))
        {
            score += 5;
        }
        if file.command[0].starts_with('/') {
            score += 2;
        }
        let replace = match &best {
            None => true,
            Some((best_score, best_file)) => {
                score > *best_score || (score == *best_score && file.path.len() < best_file.path.len())
            }
        };
        if replace {
            best = Some((score, file));
        }
    }
    best.map(|(_, file)| file)
}

/// Parse candidate desktop files and choose the primary application entry.
pub fn choose_text(files: Vec<(String, String)>, package: &str) -> Option<DesktopFile> {
    let parsed = files
        .into_iter()
        .filter_map(|(path, text)| parse(&path, &text))
        .collect();
    choose(parsed, package)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_quotes_and_field_codes_are_handled() {
        assert_eq!(
            parse_exec("\"/opt/My App/run\" --open-file \"%U\" %i"),
            Some(vec!["/opt/My App/run".to_owned(), "--open-file".to_owned()])
        );
        assert_eq!(
            parse_exec("code --unity-launch %F"),
            Some(vec!["code".to_owned(), "--unity-launch".to_owned()])
        );
        assert_eq!(parse_exec("probe %%"), Some(vec!["probe".to_owned(), "%".to_owned()]));
    }

    #[test]
    fn a_primary_entry_with_only_a_url_scheme_is_not_discarded() {
        let discord = parse(
            "/usr/share/applications/discord.desktop",
            "[Desktop Entry]\nType=Application\nName=Discord\nExec=/usr/bin/discord --url -- %u\nMimeType=x-scheme-handler/discord;\n",
        )
        .unwrap();
        assert!(!discord.url_handler);
        let chosen = choose(vec![discord], "discord").unwrap();
        assert_eq!(chosen.name.as_deref(), Some("Discord"));
        assert_eq!(chosen.path, "/usr/share/applications/discord.desktop");
    }

    #[test]
    fn choose_text_skips_a_url_handler_entry() {
        let files = vec![
            (
                "/usr/share/applications/code-url-handler.desktop".to_owned(),
                "[Desktop Entry]\nType=Application\nName=Code - URL Handler\nExec=/usr/bin/code --open-url %U\nMimeType=x-scheme-handler/code;\n".to_owned(),
            ),
            (
                "/usr/share/applications/code-oss.desktop".to_owned(),
                "[Desktop Entry]\nType=Application\nName=Code - OSS\nExec=/usr/bin/code-oss %F\nMimeType=text/plain;\n".to_owned(),
            ),
        ];
        let chosen = choose_text(files, "code").unwrap();
        assert_eq!(chosen.path, "/usr/share/applications/code-oss.desktop");
        assert_eq!(chosen.name.as_deref(), Some("Code - OSS"));
    }

    #[test]
    fn primary_entry_prefers_the_application_over_url_handler() {
        let main = parse(
            "/usr/share/applications/com.microsoft.VSCode.desktop",
            "[Desktop Entry]\nType=Application\nName=Visual Studio Code\nExec=/usr/share/code/code --unity-launch %F\nMimeType=text/plain;\n",
        )
        .unwrap();
        let url = parse(
            "/usr/share/applications/com.microsoft.VSCode.UrlHandler.desktop",
            "[Desktop Entry]\nType=Application\nName=Visual Studio Code - URL Handler\nExec=/usr/share/code/code --open-url %U\nMimeType=x-scheme-handler/vscode;\n",
        )
        .unwrap();
        assert!(url.url_handler);
        let chosen = choose(vec![url, main.clone()], "code").unwrap();
        assert_eq!(chosen.path, main.path);
        assert_eq!(chosen.command, vec!["/usr/share/code/code", "--unity-launch"]);
        assert_eq!(chosen.name.as_deref(), Some("Visual Studio Code"));
    }
}
