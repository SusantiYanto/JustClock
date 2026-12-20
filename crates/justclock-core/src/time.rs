use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};

use crate::theme::DisplayElements;

/// Display language for day names, month names, and greetings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    #[default]
    En,
    Id,
}

impl Locale {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Id => "Indonesia",
            Self::En => "English",
        }
    }
}

/// Pure, immutable time snapshot for deterministic rendering and testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeSnapshot {
    pub year: i32,
    pub month: u32,      // 1..=12
    pub day: u32,        // 1..=31
    pub weekday: u32,    // 0 = Monday .. 6 = Sunday
    pub hour_24: u32,    // 0..=23
    pub minute: u32,     // 0..=59
    pub second: u32,     // 0..=59
    pub nanosecond: u32, // 0..999_999_999
    pub tz_label: String,
}

impl TimeSnapshot {
    /// Captures the current system device local time.
    #[must_use]
    pub fn now() -> Self {
        let dt = Local::now();
        Self {
            year: dt.year(),
            month: dt.month(),
            day: dt.day(),
            weekday: dt.weekday().num_days_from_monday(),
            hour_24: dt.hour(),
            minute: dt.minute(),
            second: dt.second(),
            nanosecond: dt.nanosecond().min(999_999_999),
            tz_label: "LOCAL".to_owned(),
        }
    }

    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        year: i32,
        month: u32,
        day: u32,
        weekday: u32,
        hour_24: u32,
        minute: u32,
        second: u32,
        nanosecond: u32,
    ) -> Self {
        Self {
            year,
            month: month.clamp(1, 12),
            day: day.clamp(1, 31),
            weekday: weekday % 7,
            hour_24: hour_24 % 24,
            minute: minute % 60,
            second: second % 60,
            nanosecond: nanosecond.min(999_999_999),
            tz_label: "LOCAL".to_owned(),
        }
    }

    #[must_use]
    pub const fn hour_12(&self) -> u32 {
        match self.hour_24 % 12 {
            0 => 12,
            h => h,
        }
    }

    #[must_use]
    pub const fn is_pm(&self) -> bool {
        self.hour_24 >= 12
    }

    /// Fractional seconds in `[0.0, 60.0)` for smooth analog sweeps.
    #[must_use]
    pub fn second_f32(&self) -> f32 {
        self.second as f32 + (self.nanosecond as f32 / 1_000_000_000.0)
    }

    /// Fraction of the current minute elapsed in `[0.0, 1.0)`.
    #[must_use]
    pub fn second_progress(&self) -> f32 {
        self.second_f32() / 60.0
    }

    /// Fraction of the current hour elapsed in `[0.0, 1.0)`.
    #[must_use]
    pub fn minute_progress(&self) -> f32 {
        (self.minute as f32 + self.second_progress()) / 60.0
    }

    /// Fraction of the 24-hour day elapsed in `[0.0, 1.0)`.
    #[must_use]
    pub fn day_progress(&self) -> f32 {
        (self.hour_24 as f32 + self.minute_progress()) / 24.0
    }

    /// Returns `(day_number, weekday_0_mon_to_6_sun)` for every day in the snapshot's `(year, month)`.
    #[must_use]
    pub fn month_days(&self) -> Vec<(u32, u32)> {
        let count = days_in_month(self.year, self.month);
        let first_weekday = NaiveDate::from_ymd_opt(self.year, self.month, 1)
            .map(|d| d.weekday().num_days_from_monday())
            .unwrap_or_else(|| {
                let offset = i32::try_from(self.day.saturating_sub(1)).unwrap_or(0);
                let wd = i32::try_from(self.weekday % 7).unwrap_or(0);
                u32::try_from((wd - offset).rem_euclid(7)).unwrap_or(0)
            });
        (1..=count)
            .map(|d| (d, (first_weekday + d - 1) % 7))
            .collect()
    }
}

/// Returns the number of calendar days in `(year, month)` (`28..=31`), handling leap years.
#[must_use]
pub const fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Replaces clock/date tokens in `template` using the supplied `TimeSnapshot` and `Locale`.
#[must_use]
pub fn format_tokens(template: &str, snap: &TimeSnapshot, locale: Locale) -> String {
    if !template.contains('{') {
        return template.to_owned();
    }

    let day_name = day_name(snap.weekday, locale);
    let day_short = day_short(snap.weekday, locale);
    let month_name = month_name(snap.month, locale);
    let month_short = month_short(snap.month, locale);
    let greeting = greeting_text(snap.hour_24, locale);
    let ampm = if snap.is_pm() { "PM" } else { "AM" };
    let ampm_lower = if snap.is_pm() { "pm" } else { "am" };

    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 1..];
        if let Some(end) = after_open.find('}') {
            let key = &after_open[..end];
            match key {
                "hour_24" => push_two_digits(&mut out, snap.hour_24),
                "hour_24_short" => {
                    use std::fmt::Write;
                    let _ = write!(out, "{}", snap.hour_24);
                }
                "hour_12" => push_two_digits(&mut out, snap.hour_12()),
                "hour_12_short" => {
                    use std::fmt::Write;
                    let _ = write!(out, "{}", snap.hour_12());
                }
                "minute" => push_two_digits(&mut out, snap.minute),
                "minute_words" => out.push_str(&minute_words(snap.minute, locale)),
                "today_label" => out.push_str(match locale {
                    Locale::En => "Today is",
                    Locale::Id => "Hari ini",
                }),
                "second" => push_two_digits(&mut out, snap.second),
                "ampm" => out.push_str(ampm),
                "ampm_lower" => out.push_str(ampm_lower),
                "day_name" => out.push_str(day_name),
                "day_short" => out.push_str(day_short),
                "day_upper" => out.push_str(&day_name.to_uppercase()),
                "day_lower" => out.push_str(&day_name.to_lowercase()),
                "day_short_lower" => out.push_str(&day_short.to_lowercase()),
                "day_c1" => {
                    if let Some(ch) = day_short.chars().next() {
                        for u in ch.to_uppercase() {
                            out.push(u);
                        }
                    }
                }
                "day_c2" => {
                    if let Some(ch) = day_short.chars().nth(1) {
                        for u in ch.to_uppercase() {
                            out.push(u);
                        }
                    }
                }
                "day_c3" => {
                    if let Some(ch) = day_short.chars().nth(2) {
                        for u in ch.to_uppercase() {
                            out.push(u);
                        }
                    }
                }
                "month_name" => out.push_str(month_name),
                "month_lower" => out.push_str(&month_name.to_lowercase()),
                "month_short" => out.push_str(month_short),
                "month_short_lower" => out.push_str(&month_short.to_lowercase()),
                "month" => push_two_digits(&mut out, snap.month),
                "date" => push_two_digits(&mut out, snap.day),
                "date_short" => {
                    use std::fmt::Write;
                    let _ = write!(out, "{}", snap.day);
                }
                "year" => {
                    use std::fmt::Write;
                    let _ = write!(out, "{:04}", snap.year);
                }
                "year_short" => push_two_digits(&mut out, (snap.year.rem_euclid(100)) as u32),
                "day_minutes" => {
                    use std::fmt::Write;
                    let mins = snap.hour_24 * 60 + snap.minute;
                    let _ = write!(out, "{mins}");
                }
                "greeting" => out.push_str(greeting),
                "tz" => out.push_str(&snap.tz_label),
                _ => {
                    out.push('{');
                    out.push_str(key);
                    out.push('}');
                }
            }
            rest = &after_open[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

fn push_two_digits(out: &mut String, value: u32) {
    let clamped = value % 100;
    out.push((b'0' + (clamped / 10) as u8) as char);
    out.push((b'0' + (clamped % 10) as u8) as char);
}

#[must_use]
pub fn day_name(weekday: u32, locale: Locale) -> &'static str {
    const ID: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];
    const EN: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let idx = (weekday % 7) as usize;
    match locale {
        Locale::Id => ID[idx],
        Locale::En => EN[idx],
    }
}

#[must_use]
pub fn day_short(weekday: u32, locale: Locale) -> &'static str {
    const ID: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let idx = (weekday % 7) as usize;
    match locale {
        Locale::Id => ID[idx],
        Locale::En => EN[idx],
    }
}

#[must_use]
pub fn month_name(month: u32, locale: Locale) -> &'static str {
    const ID: [&str; 12] = [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ];
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let idx = month.saturating_sub(1).min(11) as usize;
    match locale {
        Locale::Id => ID[idx],
        Locale::En => EN[idx],
    }
}

#[must_use]
pub fn month_short(month: u32, locale: Locale) -> &'static str {
    const ID: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let idx = month.saturating_sub(1).min(11) as usize;
    match locale {
        Locale::Id => ID[idx],
        Locale::En => EN[idx],
    }
}

#[must_use]
pub fn greeting_text(hour_24: u32, locale: Locale) -> &'static str {
    match locale {
        Locale::Id => match hour_24 {
            5..=10 => "Selamat Pagi",
            11..=14 => "Selamat Siang",
            15..=17 => "Selamat Sore",
            _ => "Selamat Malam",
        },
        Locale::En => match hour_24 {
            5..=11 => "Good Morning",
            12..=17 => "Good Afternoon",
            18..=21 => "Good Evening",
            _ => "Good Night",
        },
    }
}

/// Returns human-readable minute words (`"O'Clock"`, `"Five"`, `"Fifty Nine"` / `"Tepat"`, `"Lima Puluh Sembilan"`).
#[must_use]
pub fn minute_words(minute: u32, locale: Locale) -> String {
    let m = minute % 60;
    match locale {
        Locale::En => {
            const ONES: [&str; 20] = [
                "O'Clock",
                "One",
                "Two",
                "Three",
                "Four",
                "Five",
                "Six",
                "Seven",
                "Eight",
                "Nine",
                "Ten",
                "Eleven",
                "Twelve",
                "Thirteen",
                "Fourteen",
                "Fifteen",
                "Sixteen",
                "Seventeen",
                "Eighteen",
                "Nineteen",
            ];
            const TENS: [&str; 6] = ["", "", "Twenty", "Thirty", "Forty", "Fifty"];
            if m < 20 {
                ONES[m as usize].to_owned()
            } else {
                let t = TENS[(m / 10) as usize];
                let o = m % 10;
                if o == 0 {
                    t.to_owned()
                } else {
                    format!("{t} {}", ONES[o as usize])
                }
            }
        }
        Locale::Id => {
            const ONES: [&str; 10] = [
                "Tepat", "Satu", "Dua", "Tiga", "Empat", "Lima", "Enam", "Tujuh", "Delapan",
                "Sembilan",
            ];
            match m {
                0..=9 => ONES[m as usize].to_owned(),
                10 => "Sepuluh".to_owned(),
                11 => "Sebelas".to_owned(),
                12..=19 => format!("{} Belas", ONES[(m - 10) as usize]),
                _ => {
                    let t = ONES[(m / 10) as usize];
                    let o = m % 10;
                    if o == 0 {
                        format!("{t} Puluh")
                    } else {
                        format!("{t} Puluh {}", ONES[o as usize])
                    }
                }
            }
        }
    }
}

/// Computes the exact sleep interval until the next needed clock tick.
///
/// - Seconds visible: sleeps precisely until the next second boundary (+3ms margin).
/// - Minute-only mode: sleeps precisely until the next minute boundary (+8ms margin).
#[must_use]
pub fn compute_next_wake(snap: &TimeSnapshot, needs_seconds: bool) -> Duration {
    let nanos_left_in_second = 1_000_000_000_u64.saturating_sub(u64::from(snap.nanosecond));
    if needs_seconds {
        Duration::from_nanos(nanos_left_in_second) + Duration::from_millis(3)
    } else {
        let full_seconds_left = u64::from(59_u32.saturating_sub(snap.second));
        Duration::from_secs(full_seconds_left)
            + Duration::from_nanos(nanos_left_in_second)
            + Duration::from_millis(8)
    }
}

/// Resolves a layer's token template against `display` visibility flags without mutating the preset.
/// Returns `Some((resolved_template, font_scale_factor))` or `None` if the layer should be hidden.
#[must_use]
pub fn resolve_display_template(
    template: &str,
    display: DisplayElements,
    has_dedicated_seconds: bool,
    append_fallback_seconds: bool,
) -> Option<(String, f32)> {
    let has_hour = template.contains("{hour_24}")
        || template.contains("{hour_12}")
        || template.contains("{hour_24_short}")
        || template.contains("{hour_12_short}");
    let has_min = template.contains("{minute}") || template.contains("{minute_words}");
    let has_sec = template.contains("{second}");
    let has_day = template.contains("{day_name}")
        || template.contains("{day_short}")
        || template.contains("{day_upper}")
        || template.contains("{day_lower}")
        || template.contains("{day_short_lower}")
        || template.contains("{day_c1}")
        || template.contains("{day_c2}")
        || template.contains("{day_c3}");
    let has_date = template.contains("{date}")
        || template.contains("{date_short}")
        || template.contains("{month_name}")
        || template.contains("{month_lower}")
        || template.contains("{month_short}")
        || template.contains("{month_short_lower}")
        || template.contains("{year}")
        || template.contains("{today_label}")
        || template.contains("{greeting}");

    // 1. Combined HH:MM digital time layer.
    if has_hour && has_min {
        let hour_tok = if template.contains("{hour_12_short}") {
            "{hour_12_short}"
        } else if template.contains("{hour_24_short}") {
            "{hour_24_short}"
        } else if template.contains("{hour_12}") {
            "{hour_12}"
        } else {
            "{hour_24}"
        };
        let mut parts = Vec::with_capacity(3);
        if display.show_hours {
            parts.push(hour_tok);
        }
        if display.show_minutes {
            parts.push("{minute}");
        }
        if display.show_seconds && !has_dedicated_seconds {
            parts.push("{second}");
        }
        if parts.is_empty() {
            return None;
        }
        let scale_factor = if parts.len() == 3 && !has_sec { 0.74 } else { 1.0 };
        let sep = if template.contains(':') { ":" } else { "" };
        let mut joined = if template.contains(".{second}") && parts.last() == Some(&"{second}") {
            match parts.as_slice() {
                [h, m, s] => format!("{h}{sep}{m}.{s}"),
                [first, s] => format!("{first}.{s}"),
                _ => parts.join(sep),
            }
        } else {
            parts.join(sep)
        };
        if template.contains("{ampm}") {
            joined.push_str(" {ampm}");
        }
        if template.starts_with("- ") && template.ends_with(" -") {
            joined = format!("- {joined} -");
        }
        return Some((joined, scale_factor));
    }

    // 2. Single-part hour layer (e.g., Split-Flap hour card, StandBy hour).
    if has_hour && !has_min && !has_sec {
        return display.show_hours.then(|| (template.to_owned(), 1.0));
    }

    // 3. Single-part minute layer (e.g., Split-Flap minute card, StandBy minute).
    if has_min && !has_hour && !has_sec {
        return display.show_minutes.then(|| (template.to_owned(), 1.0));
    }

    // 4. Dedicated seconds-only layer (e.g., `{second}`, `:{second}`).
    if has_sec && !has_day && !has_date && !has_hour && !has_min {
        if !display.show_seconds {
            return None;
        }
        if template.starts_with(':') && !display.show_hours && !display.show_minutes {
            return Some(("{second}".to_owned(), 1.0));
        }
        return Some((template.to_owned(), 1.0));
    }

    // 4b. Standalone AM/PM indicator layer.
    if (template.contains("{ampm}") || template.contains("{ampm_lower}"))
        && !has_hour
        && !has_min
        && !has_sec
        && !has_day
        && !has_date
    {
        return (display.show_hours || display.show_minutes).then(|| (template.to_owned(), 1.0));
    }

    // 5. Day / Date / Mixed metadata layer.
    if has_day || has_date {
        let sep = if template.contains("//") {
            "  //  "
        } else if template.contains('·') {
            "  ·  "
        } else {
            "  •  "
        };
        let normalized = template.replace("//", "•").replace('·', "•");
        let mut out_segments: Vec<String> = Vec::new();
        for seg in normalized.split('•') {
            if seg.contains("{second}") {
                if display.show_seconds {
                    out_segments.push(seg.trim().to_owned());
                }
                continue;
            }
            let mut s = seg.to_owned();
            if !display.show_day {
                for tok in [
                    "{day_name}",
                    "{day_short}",
                    "{day_upper}",
                    "{day_lower}",
                    "{day_short_lower}",
                ] {
                    s = s.replace(tok, "");
                }
            }
            if !display.show_date {
                for tok in [
                    "{date}",
                    "{date_short}",
                    "{month_name}",
                    "{month_lower}",
                    "{month_short}",
                    "{month_short_lower}",
                    "{year}",
                    "{greeting}",
                ] {
                    s = s.replace(tok, "");
                }
            }
            let cleaned = clean_metadata_segment(&s);
            if !cleaned.is_empty() {
                out_segments.push(cleaned);
            }
        }
        if append_fallback_seconds && display.show_seconds {
            out_segments.push("{second}s".to_owned());
        }
        if out_segments.is_empty() {
            return None;
        }
        return Some((out_segments.join(sep), 1.0));
    }

    Some((template.to_owned(), 1.0))
}

fn clean_metadata_segment(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| {
            matches!(c, ',' | '•' | '·' | '|' | '-' | '/' | '—' | '–')
        })
        .trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_space = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim_matches(|c: char| c == ',' || c == ' ')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_indonesian_and_english_tokens() {
        let snap = TimeSnapshot::from_parts(2026, 12, 16, 2, 20, 5, 9, 0);
        assert_eq!(
            format_tokens("{hour_24}:{minute}:{second}", &snap, Locale::Id),
            "20:05:09"
        );
        assert_eq!(
            format_tokens("{hour_12}:{minute} {ampm}", &snap, Locale::En),
            "08:05 PM"
        );
        assert_eq!(
            format_tokens("{day_name}, {date} {month_name} {year}", &snap, Locale::Id),
            "Rabu, 16 Desember 2026"
        );
        assert_eq!(
            format_tokens("{greeting} • {day_short}", &snap, Locale::En),
            "Good Evening • Wed"
        );
    }

    #[test]
    fn handles_midnight_and_noon_12h_format() {
        let midnight = TimeSnapshot::from_parts(2026, 1, 1, 3, 0, 0, 0, 0);
        let noon = TimeSnapshot::from_parts(2026, 1, 1, 3, 12, 0, 0, 0);
        assert_eq!(format_tokens("{hour_12} {ampm}", &midnight, Locale::En), "12 AM");
        assert_eq!(format_tokens("{hour_12} {ampm}", &noon, Locale::En), "12 PM");
    }

    #[test]
    fn smart_sleep_aligns_to_second_or_minute_boundary() {
        let snap = TimeSnapshot::from_parts(2026, 12, 16, 2, 20, 15, 20, 400_000_000);
        let sec_wait = compute_next_wake(&snap, true);
        assert_eq!(sec_wait, Duration::from_millis(603));

        let min_wait = compute_next_wake(&snap, false);
        assert_eq!(min_wait, Duration::from_millis(39_608));
    }

    #[test]
    fn resolves_granular_time_day_and_date_visibility() {
        let all_on = DisplayElements {
            show_hours: true,
            show_minutes: true,
            show_seconds: true,
            show_day: true,
            show_date: true,
        };
        assert_eq!(
            resolve_display_template("{hour_24}:{minute}", all_on, false, false),
            Some(("{hour_24}:{minute}:{second}".to_owned(), 0.74))
        );

        let only_min_sec = DisplayElements {
            show_hours: false,
            show_minutes: true,
            show_seconds: true,
            show_day: false,
            show_date: true,
        };
        assert_eq!(
            resolve_display_template("{hour_24}:{minute}", only_min_sec, false, false),
            Some(("{minute}:{second}".to_owned(), 1.0))
        );
        assert_eq!(
            resolve_display_template("{day_name}, {date} {month_name}", only_min_sec, false, false),
            Some(("{date} {month_name}".to_owned(), 1.0))
        );

        let only_day = DisplayElements {
            show_hours: false,
            show_minutes: false,
            show_seconds: false,
            show_day: true,
            show_date: false,
        };
        assert_eq!(
            resolve_display_template("{hour_24}:{minute}", only_day, false, false),
            None
        );
        assert_eq!(
            resolve_display_template("{day_name}, {date} {month_name}", only_day, false, false),
            Some(("{day_name}".to_owned(), 1.0))
        );
        assert_eq!(
            resolve_display_template(
                "{day_upper} {date} {month_short}  •  SEC {second}",
                only_day,
                true,
                false
            ),
            Some(("{day_upper}".to_owned(), 1.0))
        );
    }

    #[test]
    fn computes_exact_month_days_and_leap_years() {
        assert_eq!(days_in_month(2023, 12), 31);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 4), 30);

        // Dec 15, 2023 was Friday (weekday = 4); Dec 1 was Friday (4); Dec 31 was Sunday (6).
        let dec_2023 = TimeSnapshot::from_parts(2023, 12, 15, 4, 12, 0, 0, 0);
        let days = dec_2023.month_days();
        assert_eq!(days.len(), 31);
        assert_eq!(days.first(), Some(&(1, 4)));
        assert_eq!(days.get(14), Some(&(15, 4)));
        assert_eq!(days.last(), Some(&(31, 6)));
    }
}
