use crate::parse::{is_bot, Entry};

#[derive(Debug, Default)]
pub struct Filter {
    pub status: Option<u16>,
    pub status_class: Option<u16>,
    pub path_prefix: Option<String>,
    pub contains: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub bots_only: bool,
    pub no_bots: bool,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.status.is_none()
            && self.status_class.is_none()
            && self.path_prefix.is_none()
            && self.contains.is_none()
            && self.since.is_none()
            && self.until.is_none()
            && !self.bots_only
            && !self.no_bots
    }

    pub fn matches(&self, entry: &Entry) -> bool {
        if let Some(status) = self.status {
            if entry.status != status {
                return false;
            }
        }

        if let Some(class) = self.status_class {
            if entry.status / 100 != class {
                return false;
            }
        }

        if let Some(prefix) = &self.path_prefix {
            if !entry.path.starts_with(prefix) {
                return false;
            }
        }

        if let Some(needle) = &self.contains {
            if !entry.path.contains(needle) {
                return false;
            }
        }

        // Dates compare as strings because the format is zero-padded ISO.
        let date = entry.timestamp.date();
        if let Some(since) = &self.since {
            if date.as_str() < since.as_str() {
                return false;
            }
        }
        if let Some(until) = &self.until {
            if date.as_str() > until.as_str() {
                return false;
            }
        }

        if self.bots_only || self.no_bots {
            let bot = is_bot(&entry.user_agent);
            if self.bots_only && !bot {
                return false;
            }
            if self.no_bots && bot {
                return false;
            }
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_line;

    fn entry(path: &str, status: u16, ua: &str, day: u8) -> Entry {
        let line = format!(
            r#"1.1.1.1 - - [{day:02}/Jun/2026:10:00:01 +0300] "GET {path} HTTP/1.1" {status} 100 "-" "{ua}""#
        );
        parse_line(&line).expect("test line should parse")
    }

    #[test]
    fn an_empty_filter_matches_everything() {
        let filter = Filter::default();

        assert!(filter.is_empty());
        assert!(filter.matches(&entry("/", 200, "Mozilla/5.0", 21)));
        assert!(filter.matches(&entry("/x", 500, "curl/8.4.0", 1)));
    }

    #[test]
    fn filters_by_exact_status_and_by_class() {
        let exact = Filter { status: Some(404), ..Default::default() };
        assert!(exact.matches(&entry("/a", 404, "UA", 21)));
        assert!(!exact.matches(&entry("/a", 410, "UA", 21)));

        let class = Filter { status_class: Some(5), ..Default::default() };
        assert!(class.matches(&entry("/a", 503, "UA", 21)));
        assert!(!class.matches(&entry("/a", 404, "UA", 21)));
    }

    #[test]
    fn filters_by_path_prefix_and_substring() {
        let prefix = Filter { path_prefix: Some("/wp-".to_string()), ..Default::default() };
        assert!(prefix.matches(&entry("/wp-login.php", 200, "UA", 21)));
        assert!(!prefix.matches(&entry("/rooms/", 200, "UA", 21)));

        let contains = Filter { contains: Some("admin".to_string()), ..Default::default() };
        assert!(contains.matches(&entry("/wp-admin/post.php", 200, "UA", 21)));
        assert!(!contains.matches(&entry("/rooms/", 200, "UA", 21)));
    }

    #[test]
    fn date_bounds_are_inclusive() {
        let filter = Filter {
            since: Some("2026-06-10".to_string()),
            until: Some("2026-06-20".to_string()),
            ..Default::default()
        };

        assert!(filter.matches(&entry("/", 200, "UA", 10)));
        assert!(filter.matches(&entry("/", 200, "UA", 20)));
        assert!(!filter.matches(&entry("/", 200, "UA", 9)));
        assert!(!filter.matches(&entry("/", 200, "UA", 21)));
    }

    #[test]
    fn bot_filters_are_opposites() {
        let bots = Filter { bots_only: true, ..Default::default() };
        let humans = Filter { no_bots: true, ..Default::default() };

        let bot = entry("/", 200, "Googlebot/2.1", 21);
        let human = entry("/", 200, "Mozilla/5.0 (iPhone)", 21);

        assert!(bots.matches(&bot) && !bots.matches(&human));
        assert!(humans.matches(&human) && !humans.matches(&bot));
    }

    #[test]
    fn filters_combine_with_and() {
        let filter = Filter {
            status: Some(404),
            path_prefix: Some("/wp-".to_string()),
            no_bots: true,
            ..Default::default()
        };

        assert!(filter.matches(&entry("/wp-admin/x", 404, "Mozilla/5.0", 21)));
        assert!(!filter.matches(&entry("/wp-admin/x", 404, "curl/8.4.0", 21)));
        assert!(!filter.matches(&entry("/rooms/", 404, "Mozilla/5.0", 21)));
    }
}
