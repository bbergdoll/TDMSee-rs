//! TDMS object paths: `/`, `/'Group'`, `/'Group'/'Channel'`, with single quotes
//! inside names escaped by doubling them.

/// Splits a path into its group and channel names, unescaping doubled quotes.
/// Returns `(None, None)` for the file object and `(Some(group), None)` for a group.
/// Like the Swift reader this is lenient: unquoted components are accepted.
pub fn split(path: &str) -> (Option<String>, Option<String>) {
    if path == "/" {
        return (None, None);
    }
    let chars: Vec<char> = path.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '/' {
            return (None, None);
        }
        i += 1;
        let mut buffer = String::new();
        if i < chars.len() && chars[i] == '\'' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if i + 1 < chars.len() && chars[i + 1] == '\'' {
                        buffer.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                buffer.push(chars[i]);
                i += 1;
            }
        } else {
            while i < chars.len() && chars[i] != '/' {
                buffer.push(chars[i]);
                i += 1;
            }
        }
        parts.push(buffer);
    }
    let mut parts = parts.into_iter();
    (parts.next(), parts.next())
}

/// Builds the TDMS path of a group or channel.
pub fn make(group: Option<&str>, channel: Option<&str>) -> String {
    let quote = |name: &str| format!("'{}'", name.replace('\'', "''"));
    match (group, channel) {
        (None, _) => "/".to_owned(),
        (Some(g), None) => format!("/{}", quote(g)),
        (Some(g), Some(c)) => format!("/{}/{}", quote(g), quote(c)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_paths() {
        assert_eq!(split("/"), (None, None));
        assert_eq!(split("/'G'"), (Some("G".into()), None));
        assert_eq!(
            split("/'Operator''s Bench'/'it''s'"),
            (Some("Operator's Bench".into()), Some("it's".into()))
        );
        assert_eq!(split("/G/C"), (Some("G".into()), Some("C".into())));
    }

    #[test]
    fn round_trips() {
        let p = make(Some("a'b"), Some("c/d"));
        assert_eq!(split(&p), (Some("a'b".into()), Some("c/d".into())));
    }
}
