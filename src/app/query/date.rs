use super::value::{Cmp, Numeric};
use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime, TimeZone, Utc};

fn midnight(date: NaiveDate) -> NaiveDateTime {
    date.and_hms_opt(0, 0, 0).expect("valid midnight")
}
fn stamp(date: NaiveDateTime, utc: bool) -> Result<i64, String> {
    if utc {
        Ok(date.and_utc().timestamp())
    } else {
        Local
            .from_local_datetime(&date)
            .earliest()
            .map(|d| d.timestamp())
            .ok_or_else(|| "Nonexistent local date/time (DST gap)".into())
    }
}
fn day_period(start: NaiveDate, end: NaiveDate, utc: bool) -> Result<(i64, i64), String> {
    Ok((
        stamp(midnight(start), utc)?,
        stamp(midnight(end), utc)?
            .checked_sub(1)
            .ok_or("Date overflow")?,
    ))
}
fn period(s: &str, utc: bool) -> Result<(i64, i64), String> {
    let now = Utc::now();
    let today = if utc {
        now.date_naive()
    } else {
        now.with_timezone(&Local).date_naive()
    };
    let day = |date: NaiveDate| day_period(date, date.succ_opt().ok_or("Date overflow")?, utc);
    let first_month = today.with_day(1).ok_or("Date overflow")?;
    let first_year = first_month.with_month(1).ok_or("Date overflow")?;
    let week = today
        .checked_sub_signed(Duration::days(today.weekday().num_days_from_monday() as i64))
        .ok_or("Date overflow")?;
    match s {
        "today" => return day(today),
        "yesterday" => return day(today.pred_opt().ok_or("Date overflow")?),
        "tomorrow" => return day(today.succ_opt().ok_or("Date overflow")?),
        "thisweek" | "lastweek" => {
            let start = if s == "lastweek" {
                week.checked_sub_signed(Duration::days(7))
                    .ok_or("Date overflow")?
            } else {
                week
            };
            return day_period(
                start,
                start
                    .checked_add_signed(Duration::days(7))
                    .ok_or("Date overflow")?,
                utc,
            );
        }
        "thismonth" | "lastmonth" => {
            let start = if s == "lastmonth" {
                first_month
                    .checked_sub_months(Months::new(1))
                    .ok_or("Date overflow")?
            } else {
                first_month
            };
            return day_period(
                start,
                start
                    .checked_add_months(Months::new(1))
                    .ok_or("Date overflow")?,
                utc,
            );
        }
        "thisyear" | "lastyear" => {
            let start = if s == "lastyear" {
                first_year
                    .checked_sub_months(Months::new(12))
                    .ok_or("Date overflow")?
            } else {
                first_year
            };
            return day_period(
                start,
                start
                    .checked_add_months(Months::new(12))
                    .ok_or("Date overflow")?,
                utc,
            );
        }
        "mtd" | "ytd" | "qtd" => {
            let start = match s {
                "mtd" => first_month,
                "ytd" => first_year,
                _ => first_month
                    .with_month((today.month0() / 3) * 3 + 1)
                    .ok_or("Date overflow")?,
            };
            return Ok((stamp(midnight(start), utc)?, now.timestamp()));
        }
        _ => {}
    }
    let number_end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if number_end > 0 && number_end < s.len() {
        let n = s[..number_end]
            .parse::<u32>()
            .map_err(|_| "Date duration overflow")?;
        let unit = &s[number_end..];
        let seconds = match unit {
            "s" | "sec" | "secs" | "second" | "seconds" => Some(1),
            "min" | "mins" | "minute" | "minutes" => Some(60),
            "h" | "hour" | "hours" => Some(3600),
            "d" | "day" | "days" => Some(86400),
            "w" | "week" | "weeks" => Some(604800),
            _ => None,
        };
        if let Some(seconds) = seconds {
            return Ok((
                now.timestamp()
                    .checked_sub(n as i64 * seconds)
                    .ok_or("Date overflow")?,
                now.timestamp(),
            ));
        }
        if matches!(unit, "month" | "months" | "year" | "years") {
            let months = if unit.starts_with("year") {
                n.checked_mul(12).ok_or("Date overflow")?
            } else {
                n
            };
            let start = today
                .checked_sub_months(Months::new(months))
                .ok_or("Date overflow")?;
            return Ok((
                stamp(
                    start.and_time(if utc {
                        now.time()
                    } else {
                        now.with_timezone(&Local).time()
                    }),
                    utc,
                )?,
                now.timestamp(),
            ));
        }
    }
    if let Ok(date) = chrono::DateTime::parse_from_rfc3339(s) {
        return Ok((date.timestamp(), date.timestamp()));
    }
    for (format, seconds) in [
        ("%Y-%m-%dT%H:%M:%S", 1),
        ("%Y-%m-%dT%H:%M", 60),
        ("%Y-%m-%dT%H", 3600),
        ("%Y%m%dT%H%M%S", 1),
    ] {
        if let Ok(date) = NaiveDateTime::parse_from_str(&s.replace('t', "T"), format) {
            let start = stamp(date, utc)?;
            return Ok((
                start,
                start.checked_add(seconds - 1).ok_or("Date overflow")?,
            ));
        }
    }
    for format in ["%Y-%m-%d", "%Y/%m/%d", "%Y%m%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(s, format) {
            return day(date);
        }
    }
    let parts: Vec<_> = s.split(['-', '/']).collect();
    if parts.len() == 1 && s.len() == 4 {
        let year = s.parse::<i32>().map_err(|_| "Invalid year")?;
        let start = NaiveDate::from_ymd_opt(year, 1, 1).ok_or("Invalid year")?;
        return day_period(
            start,
            start
                .checked_add_months(Months::new(12))
                .ok_or("Date overflow")?,
            utc,
        );
    }
    if parts.len() == 2 {
        let (year, month) = if parts[0].len() == 4 {
            (parts[0], parts[1])
        } else if parts[1].len() == 4 {
            (parts[1], parts[0])
        } else {
            return Err("Month requires YYYY-MM or MM/YYYY".into());
        };
        let start = NaiveDate::from_ymd_opt(
            year.parse().map_err(|_| "Invalid year")?,
            month.parse().map_err(|_| "Invalid month")?,
            1,
        )
        .ok_or("Invalid month")?;
        return day_period(
            start,
            start
                .checked_add_months(Months::new(1))
                .ok_or("Date overflow")?,
            utc,
        );
    }
    Err(
        "Invalid date: use YYYY[-MM[-DD[Thh:mm:ss]]], today/yesterday, or a duration such as 2days"
            .into(),
    )
}
pub(super) fn date_numeric(s: &str, utc: bool) -> Result<Numeric<i64>, String> {
    let s = s.to_ascii_lowercase();
    let source = s.as_str();
    if let Some((lo, hi)) = source.split_once("..") {
        let start = if lo.is_empty() {
            None
        } else {
            Some(period(lo, utc)?.0)
        };
        let end = if hi.is_empty() {
            None
        } else {
            Some(period(hi, utc)?.1)
        };
        if start.is_none() && end.is_none() {
            return Err("Date range requires an endpoint".into());
        }
        if start.zip(end).is_some_and(|(a, b)| a > b) {
            return Err("Date range start exceeds end".into());
        }
        return Ok(Numeric::Range(start, end));
    }
    let (negated, source) = source
        .strip_prefix('!')
        .filter(|s| !s.starts_with('='))
        .map_or((false, source), |s| (true, s));
    let (cmp, value) = super::value::comparison(source);
    let (lo, hi) = match period(value, utc) {
        Ok(period) => period,
        Err(error) => {
            // A dash range is ambiguous with ISO date separators. Only accept
            // splits for which both complete endpoint dates parse successfully.
            let range = value
                .char_indices()
                .filter(|(_, c)| *c == '-')
                .find_map(|(i, _)| {
                    period(&value[..i], utc)
                        .ok()
                        .zip(period(&value[i + 1..], utc).ok())
                });
            if let Some(((lo, _), (_, hi))) = range {
                if lo > hi {
                    return Err("Date range start exceeds end".into());
                }
                return Ok(Numeric::Range(Some(lo), Some(hi)));
            }
            return Err(error);
        }
    };

    if negated {
        return Ok(Numeric::Outside(lo, hi));
    }
    Ok(match cmp {
        Cmp::Eq => Numeric::Range(Some(lo), Some(hi)),
        Cmp::Ne => Numeric::Outside(lo, hi),
        Cmp::Gt => Numeric::Compare(Cmp::Gt, hi),
        Cmp::Ge => Numeric::Compare(Cmp::Ge, lo),
        Cmp::Lt => Numeric::Compare(Cmp::Lt, lo),
        Cmp::Le => Numeric::Compare(Cmp::Le, hi),
    })
}
