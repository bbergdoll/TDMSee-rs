//! Number formatting that matches what the Swift app printed, so exported CSV and
//! the CLI read the same as before the port.

/// Formats like Swift's `Double.description`: shortest round-trip digits, always a
/// fractional part (`1.0`), exponential below 1e-4 and from 1e16 (`1e-05`, `1e+16`).
pub fn swift_double(v: f64) -> String {
    format_shortest(v, format!("{v:e}"))
}

/// Formats like Swift's `Float.description`.
pub fn swift_float(v: f32) -> String {
    format_shortest(v as f64, format!("{v:e}"))
}

fn format_shortest(v: f64, sci: String) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    // `sci` is Rust's shortest representation, e.g. "-1.5e16" or "5e-324".
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if (-4..16).contains(&exp) {
        let (neg, digits) = match mantissa.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, mantissa),
        };
        let digits: String = digits.chars().filter(|c| *c != '.').collect();
        let point = exp + 1; // position of the decimal point within `digits`
        let body = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if point as usize >= digits.len() {
            format!("{}{}.0", digits, "0".repeat(point as usize - digits.len()))
        } else {
            let (a, b) = digits.split_at(point as usize);
            format!("{a}.{b}")
        };
        if neg {
            format!("-{body}")
        } else {
            body
        }
    } else {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exp.abs())
    }
}

/// C-style `%.Nf`.
pub fn fixed(v: f64, decimals: usize) -> String {
    if v.is_nan() {
        return "nan".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    format!("{v:.decimals$}")
}

/// Integer with thousands separators, like Swift's `.formatted()` in en_US.
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// File size in decimal units, in the style of `ByteCountFormatter` (`.file`).
pub fn byte_count(bytes: u64) -> String {
    if bytes == 0 {
        return "Zero KB".into();
    }
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let units = [("KB", 0usize), ("MB", 1), ("GB", 2), ("TB", 2), ("PB", 2)];
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 999.5 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let (name, decimals) = units[unit];
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    format!("{text} {name}")
}

/// Percentage for the read-window summary: `<0.01%` for tiny shares, two decimals
/// under 1%, one under 10%, none above.
pub fn percent(p: f64) -> String {
    if p > 0.0 && p < 0.01 {
        return "<0.01%".into();
    }
    let digits = if p < 1.0 {
        2
    } else if p < 10.0 {
        1
    } else {
        0
    };
    format!("{p:.digits$}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_doubles() {
        assert_eq!(swift_double(1.0), "1.0");
        assert_eq!(swift_double(0.5), "0.5");
        assert_eq!(swift_double(-2.25), "-2.25");
        assert_eq!(swift_double(std::f64::consts::PI), "3.141592653589793");
        assert_eq!(swift_double(1e-5), "1e-05");
        assert_eq!(swift_double(0.0001), "0.0001");
        assert_eq!(swift_double(1e16), "1e+16");
        assert_eq!(swift_double(1234567890123456.0), "1234567890123456.0");
        assert_eq!(swift_double(1e300), "1e+300");
        assert_eq!(swift_double(5e-324), "5e-324");
        assert_eq!(swift_double(f64::NAN), "nan");
        assert_eq!(swift_double(-0.0), "-0.0");
        assert_eq!(swift_float(3.25), "3.25");
        assert_eq!(swift_float(0.1), "0.1");
    }

    #[test]
    fn grouping_and_sizes() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(grouped(100), "100");
        assert_eq!(byte_count(512), "512 bytes");
        assert_eq!(byte_count(29_019_812), "29 MB");
        assert_eq!(byte_count(2_268_401), "2.3 MB");
        assert_eq!(byte_count(25_400_000_000), "25.4 GB");
        assert_eq!(percent(0.004), "<0.01%");
        assert_eq!(percent(12.7), "13%");
        assert_eq!(percent(0.5), "0.50%");
    }
}
