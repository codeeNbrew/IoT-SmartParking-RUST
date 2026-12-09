use chrono::{DateTime, FixedOffset, SecondsFormat, Utc};

pub fn now(offset: FixedOffset) -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&offset)
}

pub fn format(time: DateTime<FixedOffset>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, false)
}

pub fn parse(text: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_keeps_offset() {
        let time = parse("2026-12-09T15:30:00+07:00").expect("valid time");
        assert_eq!(format(time), "2026-12-09T15:30:00+07:00");
    }

    #[test]
    fn parse_rejects_time_without_offset() {
        assert_eq!(parse("2026-12-09T15:30:00"), None);
    }
}
