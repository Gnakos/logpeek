use std::fmt;

/// One line of the combined log format:
///
/// ```text
/// 1.2.3.4 - - [21/Jun/2026:10:14:02 +0300] "GET /rooms/ HTTP/1.1" 200 5120 "https://ref" "UA"
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub ip: String,
    pub timestamp: Timestamp,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub bytes: u64,
    pub referer: String,
    pub user_agent: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Timestamp {
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn hour_bucket(&self) -> String {
        format!("{} {:02}:00", self.date(), self.hour)
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {:02}:{:02}:{:02}",
            self.date(),
            self.hour,
            self.minute,
            self.second
        )
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn parse_month(name: &str) -> Option<u8> {
    MONTHS
        .iter()
        .position(|m| m.eq_ignore_ascii_case(name))
        .map(|i| i as u8 + 1)
}

fn parse_timestamp(raw: &str) -> Option<Timestamp> {
    // 21/Jun/2026:10:14:02 +0300  - the offset is ignored on purpose; a server's
    // logs are all in one timezone and converting would only confuse the output.
    let (date_part, time_part) = raw.split_once(':')?;
    let mut date = date_part.split('/');

    let day = date.next()?.parse().ok()?;
    let month = parse_month(date.next()?)?;
    let year = date.next()?.parse().ok()?;

    let time = time_part.split(' ').next()?;
    let mut clock = time.split(':');

    Some(Timestamp {
        year,
        month,
        day,
        hour: clock.next()?.parse().ok()?,
        minute: clock.next()?.parse().ok()?,
        second: clock.next()?.parse().ok()?,
    })
}

/// Reads the next `"..."` field starting at `from`, returning the contents and the
/// index just past the closing quote.
fn quoted(line: &str, from: usize) -> Option<(&str, usize)> {
    let bytes = line.as_bytes();
    let start = line[from..].find('"')? + from + 1;

    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'"' && bytes[i - 1] != b'\\' {
            return Some((&line[start..i], i + 1));
        }
        i += 1;
    }

    None
}

pub fn parse_line(line: &str) -> Option<Entry> {
    let line = line.trim_end();
    if line.is_empty() {
        return None;
    }

    let ip = line.split_whitespace().next()?;

    let open = line.find('[')?;
    let close = line[open..].find(']')? + open;
    let timestamp = parse_timestamp(&line[open + 1..close])?;

    let (request, after_request) = quoted(line, close)?;
    let mut request_parts = request.split(' ');
    let method = request_parts.next().unwrap_or("-");
    // Malformed requests ("GET" with no path, or raw junk from a scanner) still
    // deserve a row - they are often the interesting ones.
    let path = request_parts.next().unwrap_or("-");

    let mut rest = line[after_request..].split_whitespace();
    let status: u16 = rest.next()?.parse().ok()?;
    let bytes: u64 = match rest.next() {
        Some("-") | None => 0,
        Some(value) => value.parse().unwrap_or(0),
    };

    let (referer, after_referer) = quoted(line, after_request).unwrap_or(("-", after_request));
    let (user_agent, _) = quoted(line, after_referer).unwrap_or(("-", after_referer));

    Some(Entry {
        ip: ip.to_string(),
        timestamp,
        method: method.to_string(),
        path: path.to_string(),
        status,
        bytes,
        referer: referer.to_string(),
        user_agent: user_agent.to_string(),
    })
}

/// Strips the query string so /rooms/?page=2 and /rooms/ group together.
pub fn normalize_path(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

const BOT_MARKERS: [&str; 16] = [
    "bot", "crawler", "spider", "slurp", "bingpreview", "facebookexternalhit",
    "wordpress/", "curl/", "wget/", "python-requests", "go-http-client", "scrapy",
    "headlesschrome", "semrush", "ahrefs", "gptbot",
];

pub fn is_bot(user_agent: &str) -> bool {
    let ua = user_agent.to_lowercase();
    BOT_MARKERS.iter().any(|marker| ua.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r#"203.0.113.9 - - [21/Jun/2026:10:14:02 +0300] "GET /rooms/?page=2 HTTP/1.1" 200 5120 "https://example.com/" "Mozilla/5.0 (Windows NT 10.0)""#;

    #[test]
    fn parses_a_combined_log_line() {
        let entry = parse_line(LINE).expect("should parse");

        assert_eq!(entry.ip, "203.0.113.9");
        assert_eq!(entry.method, "GET");
        assert_eq!(entry.path, "/rooms/?page=2");
        assert_eq!(entry.status, 200);
        assert_eq!(entry.bytes, 5120);
        assert_eq!(entry.referer, "https://example.com/");
        assert_eq!(entry.timestamp.to_string(), "2026-06-21 10:14:02");
    }

    #[test]
    fn a_dash_for_bytes_counts_as_zero() {
        let line = r#"1.1.1.1 - - [01/Jan/2026:00:00:01 +0000] "GET / HTTP/1.1" 304 - "-" "UA""#;
        assert_eq!(parse_line(line).unwrap().bytes, 0);
    }

    #[test]
    fn handles_escaped_quotes_in_the_user_agent() {
        let line = r#"1.1.1.1 - - [01/Jan/2026:00:00:01 +0000] "GET / HTTP/1.1" 200 10 "-" "Mozilla/5.0 \"weird\" agent""#;
        let entry = parse_line(line).unwrap();

        assert!(entry.user_agent.contains("weird"));
    }

    #[test]
    fn keeps_junk_requests_from_scanners() {
        let line = r#"1.1.1.1 - - [01/Jan/2026:00:00:01 +0000] "\x16\x03\x01" 400 0 "-" "-""#;
        let entry = parse_line(line).unwrap();

        assert_eq!(entry.status, 400);
        assert_eq!(entry.path, "-");
    }

    #[test]
    fn rejects_lines_that_are_not_access_logs() {
        assert!(parse_line("").is_none());
        assert!(parse_line("2026/06/21 10:14:02 [error] 123#0: upstream timed out").is_none());
        assert!(parse_line("just some text").is_none());
    }

    #[test]
    fn rejects_a_broken_timestamp() {
        let line = r#"1.1.1.1 - - [21/Xyz/2026:10:14:02 +0300] "GET / HTTP/1.1" 200 1 "-" "-""#;
        assert!(parse_line(line).is_none());
    }

    #[test]
    fn normalize_path_drops_the_query_string() {
        assert_eq!(normalize_path("/rooms/?page=2&sort=price"), "/rooms/");
        assert_eq!(normalize_path("/rooms/"), "/rooms/");
    }

    #[test]
    fn hour_buckets_group_by_the_hour() {
        let entry = parse_line(LINE).unwrap();
        assert_eq!(entry.timestamp.hour_bucket(), "2026-06-21 10:00");
    }

    #[test]
    fn spots_the_usual_bots_and_tools() {
        assert!(is_bot("Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)"));
        assert!(is_bot("curl/8.4.0"));
        assert!(is_bot("AhrefsBot/7.0"));
        assert!(is_bot("python-requests/2.31.0"));
        assert!(!is_bot("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)"));
    }

    #[test]
    fn timestamps_are_ordered_chronologically() {
        let earlier = parse_line(
            r#"1.1.1.1 - - [21/Jun/2026:09:00:00 +0300] "GET / HTTP/1.1" 200 1 "-" "-""#,
        )
        .unwrap();

        assert!(earlier.timestamp < parse_line(LINE).unwrap().timestamp);
    }
}
