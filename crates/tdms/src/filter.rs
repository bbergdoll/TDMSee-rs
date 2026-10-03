//! The channel filter: plain text matches any channel containing it (ignoring
//! case); `*` and `?` act as wildcards over the whole name, so `CAN*` matches every
//! channel starting with CAN and `CH_?1` matches `CH_H1` and `CH_L1`.

/// True when `name` passes the filter `pattern`. An empty pattern matches everything.
pub fn matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return true;
    }
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    if pattern.contains(&'*') || pattern.contains(&'?') {
        wildcard(&pattern, &name)
    } else {
        name.windows(pattern.len()).any(|w| w == pattern.as_slice())
    }
}

/// Iterative glob match with backtracking on the last `*`.
fn wildcard(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((sp, st)) = star {
            p = sp + 1;
            t = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn plain_text_is_case_insensitive_substring() {
        assert!(matches("", "anything"));
        assert!(matches("  ", "anything"));
        assert!(matches("volt", "VBatt Voltage"));
        assert!(!matches("amp", "VBatt Voltage"));
    }

    #[test]
    fn wildcards_match_whole_name() {
        assert!(matches("Air*", "AirPressureHigh"));
        assert!(matches("air*", "AirPressureHigh"));
        assert!(!matches("Air*", "xAir"));
        assert!(matches("CH_?1", "CH_H1"));
        assert!(matches("CH_?1", "CH_L1"));
        assert!(!matches("CH_?1", "CH_HH1"));
        assert!(matches("*Press*High", "AirPressureHigh"));
        assert!(matches("a*b*c", "aXbYbZc"));
    }
}
