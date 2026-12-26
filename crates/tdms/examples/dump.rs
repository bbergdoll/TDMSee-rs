//! Dumps every channel of a TDMS file as JSON lines, for checking the reader
//! against another implementation:
//!
//!     cargo run -p tdmsee-core --example dump -- file.tdms

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_number(v: f64) -> String {
    if v.is_finite() {
        format!("{v:e}")
    } else {
        json_string(&v.to_string())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: dump <file.tdms>")?;
    let mut reader = tdms::TdmsReader::open_complete(&path)?;
    let file = reader.file_model();
    let props = |p: &[tdms::Property]| {
        p.iter()
            .map(|p| format!("{}:{}", json_string(&p.name), json_string(&p.value)))
            .collect::<Vec<_>>()
            .join(",")
    };
    println!("{{\"file\":{{{}}}}}", props(&file.properties));
    for group in &file.groups {
        println!(
            "{{\"group\":{},\"properties\":{{{}}}}}",
            json_string(&group.name),
            props(&group.properties)
        );
    }
    for channel in file.channels() {
        let window = reader.read_channel(channel.id, 0, channel.data_count, &mut |_| {})?;
        let values: Vec<String> = window.values.iter().map(|v| json_number(*v)).collect();
        let has_text = window.strings.is_some() || window.timestamps.is_some();
        let strings = has_text.then(|| {
            (0..window.len())
                .filter_map(|i| window.text(i, tdms::TimeZone::Utc))
                .map(|t| json_string(&t))
                .collect::<Vec<_>>()
                .join(",")
        });
        println!(
            "{{\"group\":{},\"channel\":{},\"type\":{},\"count\":{},\"unit\":{},\"rate\":{},\"properties\":{{{}}},\"values\":[{}],\"strings\":{}}}",
            json_string(&channel.group),
            json_string(&channel.name),
            json_string(channel.type_name()),
            channel.data_count,
            channel.unit.as_deref().map_or("null".into(), json_string),
            channel.sample_rate.map_or("null".into(), json_number),
            props(&channel.properties),
            values.join(","),
            strings.map_or("null".into(), |s| format!("[{s}]")),
        );
    }
    Ok(())
}
