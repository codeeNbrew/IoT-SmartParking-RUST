use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, SecondsFormat, TimeDelta, Utc};

pub const DATE_FORMAT: &str = "%Y-%m-%d";

pub fn now(offset: FixedOffset) -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&offset)
}

pub fn format(time: DateTime<FixedOffset>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, false)
}

pub fn parse(text: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(text).ok()
}

pub fn parse_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), DATE_FORMAT).ok()
}

pub fn date_part(time: &str) -> String {
    parse(time)
        .map(|time| time.format(DATE_FORMAT).to_string())
        .unwrap_or_default()
}

pub fn start_of_day(date: NaiveDate, offset: FixedOffset) -> Option<String> {
    date.and_time(NaiveTime::MIN)
        .and_local_timezone(offset)
        .single()
        .map(format)
}

pub fn end_of_day(date: NaiveDate, offset: FixedOffset) -> Option<String> {
    (date.and_time(NaiveTime::MIN) + TimeDelta::days(1) - TimeDelta::seconds(1))
        .and_local_timezone(offset)
        .single()
        .map(format)
}

pub fn day_range(date: NaiveDate, offset: FixedOffset) -> Option<(String, String)> {
    let next = date.succ_opt()?;
    Some((start_of_day(date, offset)?, start_of_day(next, offset)?))
}

pub fn minutes_between(start: &str, end: &str) -> Option<i64> {
    let minutes = (parse(end)? - parse(start)?).num_minutes();
    (minutes >= 0).then_some(minutes)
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

    fn offset() -> FixedOffset {
        FixedOffset::east_opt(7 * 3600).expect("valid offset")
    }

    #[test]
    fn day_range_covers_whole_day() {
        let date = parse_date("2026-12-31").expect("valid date");
        assert_eq!(
            day_range(date, offset()),
            Some((
                "2026-12-31T00:00:00+07:00".to_owned(),
                "2027-01-01T00:00:00+07:00".to_owned()
            ))
        );
    }

    #[test]
    fn end_of_day_is_last_second() {
        let date = parse_date("2026-12-31").expect("valid date");
        assert_eq!(
            end_of_day(date, offset()).as_deref(),
            Some("2026-12-31T23:59:59+07:00")
        );
    }

    #[test]
    fn minutes_between_rejects_reversed_range() {
        let start = "2026-12-10T08:00:00+07:00";
        let end = "2026-12-10T10:15:00+07:00";
        assert_eq!(minutes_between(start, end), Some(135));
        assert_eq!(minutes_between(end, start), None);
    }
}
