//! Month grids for the calendar view, and the events saved on its days.

use std::fs;
use std::path::PathBuf;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// An event on one day of the calendar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    pub date: Date,
    pub title: String,
}

#[derive(Serialize, Deserialize)]
struct StoredEvent {
    date: String,
    title: String,
}

/// Weekday headings, Monday first.
pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Today's date in the local time zone.
pub fn today() -> Date {
    jiff::Zoned::now().date()
}

/// The first day of the month `date` falls in.
pub fn month_start(date: Date) -> Date {
    Date::new(date.year(), date.month(), 1).expect("the first of a valid month is a valid date")
}

/// The first day of the month `delta` months after `month`, or `None` past
/// the range `jiff` can represent.
pub fn shift_month(month: Date, delta: i32) -> Option<Date> {
    let months = i32::from(month.year()) * 12 + i32::from(month.month()) - 1 + delta;
    let year = i16::try_from(months.div_euclid(12)).ok()?;
    let month = (months.rem_euclid(12) + 1) as i8;
    Date::new(year, month, 1).ok()
}

/// The days of `month` in six Monday-first weeks. Days outside the month are
/// `None`, so the grid keeps the same height every month.
pub fn weeks(month: Date) -> [[Option<Date>; 7]; 6] {
    let first = month_start(month);
    let offset = usize::from(first.weekday().to_monday_zero_offset() as u8);
    let days = usize::from(first.days_in_month() as u8);
    let mut grid = [[None; 7]; 6];
    for (index, cell) in grid.iter_mut().flatten().enumerate() {
        let Some(day) = index.checked_sub(offset).filter(|day| *day < days) else {
            continue;
        };
        *cell = Date::new(first.year(), first.month(), (day + 1) as i8).ok();
    }
    grid
}

/// `$XDG_DATA_HOME/risland/calendar.json`.
fn events_path() -> PathBuf {
    crate::util::data_dir()
        .join("risland")
        .join("calendar.json")
}

/// Reads the saved events, skipping entries that cannot be read.
pub fn load_events() -> Vec<CalendarEvent> {
    let Ok(text) = fs::read_to_string(events_path()) else {
        return Vec::new();
    };
    parse_events(&text)
}

fn parse_events(text: &str) -> Vec<CalendarEvent> {
    let Ok(stored) = serde_json::from_str::<Vec<StoredEvent>>(text) else {
        return Vec::new();
    };
    stored
        .into_iter()
        .filter_map(|event| {
            let date = event.date.parse::<Date>().ok()?;
            let title = event.title.trim();
            (!title.is_empty()).then(|| CalendarEvent {
                date,
                title: title.to_owned(),
            })
        })
        .collect()
}

fn encode_events(events: &[CalendarEvent]) -> String {
    let stored: Vec<StoredEvent> = events
        .iter()
        .map(|event| StoredEvent {
            date: event.date.to_string(),
            title: event.title.clone(),
        })
        .collect();
    serde_json::to_string_pretty(&stored).unwrap_or_else(|_| "[]".to_owned())
}

pub fn save_events(events: &[CalendarEvent]) {
    let path = events_path();
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, encode_events(events)));
    if let Err(e) = written {
        eprintln!("risland: cannot save {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::Date;

    use super::{CalendarEvent, encode_events, month_start, parse_events, shift_month, weeks};

    fn date(year: i16, month: i8, day: i8) -> Date {
        Date::new(year, month, day).expect("test date is valid")
    }

    #[test]
    fn shifts_months_across_years() {
        assert_eq!(
            shift_month(date(2026, 12, 1), 1),
            Some(date(2027, 1, 1)),
            "forward into a new year"
        );
        assert_eq!(
            shift_month(date(2026, 1, 1), -1),
            Some(date(2025, 12, 1)),
            "back into the previous year"
        );
        assert_eq!(
            shift_month(date(2026, 6, 15), 0),
            Some(date(2026, 6, 1)),
            "the result is always the first of the month"
        );
    }

    #[test]
    fn month_starts_on_the_first() {
        assert_eq!(month_start(date(2024, 2, 29)), date(2024, 2, 1), "leap day");
    }

    #[test]
    fn grid_starts_on_monday_and_ends_inside_six_weeks() {
        let grid = weeks(date(2024, 1, 1));
        assert_eq!(grid[0][0], Some(date(2024, 1, 1)), "Jan 2024 starts Monday");
        assert_eq!(grid[4][2], Some(date(2024, 1, 31)), "last day of January");
        assert!(
            grid[4][3..].iter().all(Option::is_none),
            "nothing after January"
        );
        assert!(
            grid[5].iter().all(Option::is_none),
            "the sixth week stays empty"
        );
    }

    #[test]
    fn grid_has_all_leap_days() {
        let grid = weeks(date(2024, 2, 10));
        let days: Vec<Date> = grid.iter().flatten().flatten().copied().collect();
        assert_eq!(days.len(), 29, "February 2024 has 29 days");
        assert_eq!(days[0], date(2024, 2, 1), "first day");
        assert_eq!(days[28], date(2024, 2, 29), "last day");
        assert_eq!(
            grid[0][3],
            Some(date(2024, 2, 1)),
            "February 2024 starts on Thursday"
        );
    }

    #[test]
    fn events_round_trip_through_json() {
        let events = vec![
            CalendarEvent {
                date: date(2026, 12, 22),
                title: "Dentist".to_owned(),
            },
            CalendarEvent {
                date: date(2027, 1, 4),
                title: "Back to work".to_owned(),
            },
        ];
        assert_eq!(
            parse_events(&encode_events(&events)),
            events,
            "saved events load again"
        );
    }

    #[test]
    fn event_parsing_skips_bad_entries() {
        let text = r#"[
            { "date": "2026-12-22", "title": "  Lunch  " },
            { "date": "not a date", "title": "Nope" },
            { "date": "2026-12-23", "title": "   " }
        ]"#;
        assert_eq!(
            parse_events(text),
            vec![CalendarEvent {
                date: date(2026, 12, 22),
                title: "Lunch".to_owned(),
            }],
            "bad dates and empty titles are dropped"
        );
        assert!(
            parse_events("not json").is_empty(),
            "a corrupt file gives no events"
        );
    }
}
