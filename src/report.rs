use std::io::{self, Write};

use crate::stats::{top, top_status, Stats};

const BAR_WIDTH: usize = 28;

pub fn write_text<W: Write>(
    out: &mut W,
    stats: &Stats,
    limit: usize,
    filtered: bool,
) -> io::Result<()> {
    writeln!(out)?;

    if let (Some(first), Some(last)) = (stats.first, stats.last) {
        writeln!(out, "Window      {first}  ->  {last}")?;
    }

    writeln!(out, "Requests    {}", stats.parsed)?;
    writeln!(out, "Unique IPs  {}", stats.unique_ips())?;
    writeln!(out, "Transferred {}", human(stats.bytes))?;

    if stats.parsed > 0 {
        let percent = stats.bot_hits as f64 / stats.parsed as f64 * 100.0;
        writeln!(out, "Bot traffic {} ({percent:.0}%)", stats.bot_hits)?;
    }

    if stats.invalid > 0 {
        writeln!(out, "Unparsed    {} lines", stats.invalid)?;
    }

    if filtered {
        writeln!(out, "Excluded    {} by the filter", stats.filtered_out())?;
    }

    section(out, "Status codes")?;
    for class in 1..=5u16 {
        let count = stats.status_class(class);
        if count > 0 {
            writeln!(out, "  {class}xx {:>9}  {}", count, bar(count, stats.parsed))?;
        }
    }

    writeln!(out)?;
    for (code, count) in top_status(&stats.status) {
        writeln!(out, "  {code}  {:>8}  {}", count, bar(count, stats.parsed))?;
    }

    table(out, "Top paths", &top(&stats.paths, limit), stats.parsed)?;

    if !stats.not_found.is_empty() {
        table(out, "Missing pages (404)", &top(&stats.not_found, limit), stats.parsed)?;
    }

    table(out, "Top IPs", &top(&stats.ips, limit), stats.parsed)?;

    if !stats.referers.is_empty() {
        table(out, "Referers", &top(&stats.referers, limit), stats.parsed)?;
    }

    if !stats.agents.is_empty() {
        table(out, "Bots", &top(&stats.agents, limit), stats.parsed)?;
    }

    let mut hours: Vec<(String, u64)> = stats.hours.iter().map(|(k, v)| (k.clone(), *v)).collect();
    hours.sort_by(|a, b| a.0.cmp(&b.0));

    if hours.len() > 1 {
        let peak = hours.iter().map(|(_, count)| *count).max().unwrap_or(1);
        section(out, "By hour")?;
        for (hour, count) in hours.iter().take(48) {
            writeln!(out, "  {hour}  {:>7}  {}", count, bar(*count, peak))?;
        }
    }

    Ok(())
}

fn section<W: Write>(out: &mut W, title: &str) -> io::Result<()> {
    writeln!(out, "\n{title}")
}

fn table<W: Write>(out: &mut W, title: &str, rows: &[(String, u64)], total: u64) -> io::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }

    section(out, title)?;
    let width = rows.iter().map(|(key, _)| display_width(key)).max().unwrap_or(0).min(60);

    for (key, count) in rows {
        let shown = truncate(key, 60);
        let padding = width.saturating_sub(display_width(&shown));
        writeln!(
            out,
            "  {shown}{:padding$}  {:>7}  {}",
            "",
            count,
            bar(*count, total),
            padding = padding
        )?;
    }

    Ok(())
}

fn bar(count: u64, total: u64) -> String {
    if total == 0 {
        return String::new();
    }

    let filled = (count as f64 / total as f64 * BAR_WIDTH as f64).round() as usize;
    "#".repeat(filled.min(BAR_WIDTH))
}

fn display_width(value: &str) -> usize {
    value.chars().count()
}

fn truncate(value: &str, max: usize) -> String {
    if display_width(value) <= max {
        return value.to_string();
    }

    let keep: String = value.chars().take(max - 1).collect();
    format!("{keep}~")
}

pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;

    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Hand-rolled so the tool stays dependency free. The shapes here are flat and
/// the keys are paths and IPs, so escaping quotes and backslashes is enough.
pub fn write_json<W: Write>(out: &mut W, stats: &Stats, limit: usize) -> io::Result<()> {
    writeln!(out, "{{")?;
    writeln!(out, "  \"requests\": {},", stats.parsed)?;
    writeln!(out, "  \"lines_read\": {},", stats.lines)?;
    writeln!(out, "  \"unparsed\": {},", stats.invalid)?;
    writeln!(out, "  \"filtered_out\": {},", stats.filtered_out())?;
    writeln!(out, "  \"unique_ips\": {},", stats.unique_ips())?;
    writeln!(out, "  \"bytes\": {},", stats.bytes)?;
    writeln!(out, "  \"bot_hits\": {},", stats.bot_hits)?;

    if let Some(first) = stats.first {
        writeln!(out, "  \"from\": \"{first}\",")?;
    }
    if let Some(last) = stats.last {
        writeln!(out, "  \"to\": \"{last}\",")?;
    }

    write!(out, "  \"status\": {{")?;
    let status = top_status(&stats.status);
    for (i, (code, count)) in status.iter().enumerate() {
        if i > 0 {
            write!(out, ",")?;
        }
        write!(out, "\"{code}\": {count}")?;
    }
    writeln!(out, "}},")?;

    json_object(out, "paths", &top(&stats.paths, limit), true)?;
    json_object(out, "not_found", &top(&stats.not_found, limit), true)?;
    json_object(out, "ips", &top(&stats.ips, limit), true)?;
    json_object(out, "referers", &top(&stats.referers, limit), true)?;
    json_object(out, "bots", &top(&stats.agents, limit), false)?;

    writeln!(out, "}}")
}

fn json_object<W: Write>(
    out: &mut W,
    name: &str,
    rows: &[(String, u64)],
    comma: bool,
) -> io::Result<()> {
    write!(out, "  \"{name}\": {{")?;

    for (i, (key, count)) in rows.iter().enumerate() {
        if i > 0 {
            write!(out, ", ")?;
        }
        write!(out, "\"{}\": {count}", escape(key))?;
    }

    writeln!(out, "}}{}", if comma { "," } else { "" })
}

pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());

    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_scale_to_the_total() {
        assert_eq!(bar(0, 100), "");
        assert_eq!(bar(100, 100).len(), BAR_WIDTH);
        assert_eq!(bar(50, 100).len(), BAR_WIDTH / 2);
        assert_eq!(bar(5, 0), "");
    }

    #[test]
    fn long_keys_are_truncated_with_a_marker() {
        let long = "/a".repeat(50);
        let shown = truncate(&long, 20);

        assert_eq!(display_width(&shown), 20);
        assert!(shown.ends_with('~'));
    }

    #[test]
    fn truncate_leaves_short_keys_alone() {
        assert_eq!(truncate("/rooms/", 20), "/rooms/");
    }

    #[test]
    fn human_reports_sensible_units() {
        assert_eq!(human(999), "999 B");
        assert_eq!(human(1024), "1.0 KB");
        assert_eq!(human(1024 * 1024 * 3), "3.0 MB");
    }

    #[test]
    fn escape_handles_quotes_and_control_characters() {
        assert_eq!(escape(r#"/a"b"#), r#"/a\"b"#);
        assert_eq!(escape("/a\\b"), "/a\\\\b");
        assert_eq!(escape("/a\nb"), "/a\\nb");
        assert_eq!(escape("/a\u{1}b"), "/a\\u0001b");
    }

    #[test]
    fn json_output_is_parseable_shaped() {
        let mut stats = Stats::default();
        stats.parsed = 2;
        stats.paths.insert("/a\"quote".to_string(), 2);

        let mut buffer = Vec::new();
        write_json(&mut buffer, &stats, 10).unwrap();
        let text = String::from_utf8(buffer).unwrap();

        assert!(text.starts_with('{'));
        assert!(text.trim_end().ends_with('}'));
        assert!(text.contains(r#""/a\"quote": 2"#));
    }
}
