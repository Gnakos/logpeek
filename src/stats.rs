use std::collections::HashMap;

use crate::parse::{is_bot, normalize_path, Entry, Timestamp};

#[derive(Debug, Default)]
pub struct Stats {
    /// Every line read, whatever it was.
    pub lines: u64,
    /// Lines that were not access log entries at all.
    pub invalid: u64,
    /// Entries that passed the filter and are counted below.
    pub parsed: u64,
    pub bytes: u64,
    pub bot_hits: u64,
    pub first: Option<Timestamp>,
    pub last: Option<Timestamp>,
    pub status: HashMap<u16, u64>,
    pub paths: HashMap<String, u64>,
    pub ips: HashMap<String, u64>,
    pub agents: HashMap<String, u64>,
    pub hours: HashMap<String, u64>,
    pub not_found: HashMap<String, u64>,
    pub referers: HashMap<String, u64>,
}

impl Stats {
    pub fn add(&mut self, entry: &Entry) {
        self.parsed += 1;
        self.bytes += entry.bytes;

        if self.first.is_none() || Some(entry.timestamp) < self.first {
            self.first = Some(entry.timestamp);
        }
        if self.last.is_none() || Some(entry.timestamp) > self.last {
            self.last = Some(entry.timestamp);
        }

        *self.status.entry(entry.status).or_insert(0) += 1;
        *self.hours.entry(entry.timestamp.hour_bucket()).or_insert(0) += 1;
        *self.ips.entry(entry.ip.clone()).or_insert(0) += 1;

        let path = normalize_path(&entry.path).to_string();
        *self.paths.entry(path.clone()).or_insert(0) += 1;

        if entry.status == 404 {
            *self.not_found.entry(path).or_insert(0) += 1;
        }

        if is_bot(&entry.user_agent) {
            self.bot_hits += 1;
            *self.agents.entry(entry.user_agent.clone()).or_insert(0) += 1;
        }

        if entry.referer != "-" && !entry.referer.is_empty() {
            if let Some(host) = referer_host(&entry.referer) {
                *self.referers.entry(host).or_insert(0) += 1;
            }
        }
    }

    pub fn status_class(&self, class: u16) -> u64 {
        self.status
            .iter()
            .filter(|(code, _)| **code / 100 == class)
            .map(|(_, count)| count)
            .sum()
    }

    pub fn unique_ips(&self) -> usize {
        self.ips.len()
    }

    /// Valid entries that the filter excluded.
    pub fn filtered_out(&self) -> u64 {
        self.lines
            .saturating_sub(self.invalid)
            .saturating_sub(self.parsed)
    }
}

pub fn referer_host(referer: &str) -> Option<String> {
    let without_scheme = referer
        .strip_prefix("https://")
        .or_else(|| referer.strip_prefix("http://"))?;

    let host = without_scheme.split('/').next()?;
    if host.is_empty() {
        return None;
    }

    Some(host.trim_start_matches("www.").to_lowercase())
}

/// Highest counts first, ties broken by key so repeated runs agree.
pub fn top(map: &HashMap<String, u64>, limit: usize) -> Vec<(String, u64)> {
    let mut entries: Vec<(String, u64)> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();

    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.truncate(limit);
    entries
}

pub fn top_status(map: &HashMap<u16, u64>) -> Vec<(u16, u64)> {
    let mut entries: Vec<(u16, u64)> = map.iter().map(|(k, v)| (*k, *v)).collect();
    entries.sort_by_key(|(code, _)| *code);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_line;

    fn log() -> Vec<Entry> {
        let lines = [
            r#"1.1.1.1 - - [21/Jun/2026:10:00:01 +0300] "GET /rooms/ HTTP/1.1" 200 500 "https://www.google.com/search?q=x" "Mozilla/5.0""#,
            r#"1.1.1.1 - - [21/Jun/2026:10:05:01 +0300] "GET /rooms/?page=2 HTTP/1.1" 200 400 "-" "Mozilla/5.0""#,
            r#"2.2.2.2 - - [21/Jun/2026:11:00:01 +0300] "GET /old-page HTTP/1.1" 404 0 "-" "Mozilla/5.0""#,
            r#"3.3.3.3 - - [21/Jun/2026:11:30:01 +0300] "GET /sitemap.xml HTTP/1.1" 200 2000 "-" "Googlebot/2.1""#,
            r#"4.4.4.4 - - [21/Jun/2026:11:45:01 +0300] "POST /wp-login.php HTTP/1.1" 403 100 "-" "curl/8.4.0""#,
        ];

        lines.iter().filter_map(|line| parse_line(line)).collect()
    }

    fn collect() -> Stats {
        let mut stats = Stats::default();
        for entry in log() {
            stats.lines += 1;
            stats.add(&entry);
        }
        stats
    }

    #[test]
    fn counts_requests_and_bytes() {
        let stats = collect();

        assert_eq!(stats.parsed, 5);
        assert_eq!(stats.bytes, 3000);
        assert_eq!(stats.unique_ips(), 4);
    }

    #[test]
    fn groups_paths_ignoring_the_query_string() {
        let stats = collect();
        assert_eq!(stats.paths.get("/rooms/"), Some(&2));
    }

    #[test]
    fn tracks_status_classes() {
        let stats = collect();

        assert_eq!(stats.status_class(2), 3);
        assert_eq!(stats.status_class(4), 2);
        assert_eq!(stats.status_class(5), 0);
    }

    #[test]
    fn records_404_paths_separately() {
        let stats = collect();

        assert_eq!(stats.not_found.get("/old-page"), Some(&1));
        assert_eq!(stats.not_found.len(), 1);
    }

    #[test]
    fn counts_bot_traffic() {
        let stats = collect();

        assert_eq!(stats.bot_hits, 2);
        assert!(stats.agents.contains_key("curl/8.4.0"));
    }

    #[test]
    fn buckets_traffic_by_hour() {
        let stats = collect();

        assert_eq!(stats.hours.get("2026-06-21 10:00"), Some(&2));
        assert_eq!(stats.hours.get("2026-06-21 11:00"), Some(&3));
    }

    #[test]
    fn remembers_the_window_it_covered() {
        let stats = collect();

        assert_eq!(stats.first.unwrap().to_string(), "2026-06-21 10:00:01");
        assert_eq!(stats.last.unwrap().to_string(), "2026-06-21 11:45:01");
    }

    #[test]
    fn referer_host_is_normalised() {
        assert_eq!(referer_host("https://www.Google.com/search?q=x").as_deref(), Some("google.com"));
        assert_eq!(referer_host("http://example.com").as_deref(), Some("example.com"));
        assert_eq!(referer_host("-"), None);
        assert_eq!(referer_host("android-app://com.example"), None);
    }

    #[test]
    fn top_breaks_ties_by_key() {
        let mut map = HashMap::new();
        map.insert("b".to_string(), 5);
        map.insert("a".to_string(), 5);
        map.insert("c".to_string(), 9);

        assert_eq!(
            top(&map, 3),
            vec![("c".to_string(), 9), ("a".to_string(), 5), ("b".to_string(), 5)]
        );
    }

    #[test]
    fn unparsed_and_filtered_lines_are_counted_apart() {
        let mut stats = collect();
        stats.lines += 4;
        stats.invalid = 1;

        // 9 lines read, 1 junk, 5 counted -> 3 were valid but filtered out.
        assert_eq!(stats.lines, 9);
        assert_eq!(stats.filtered_out(), 3);
    }
}
