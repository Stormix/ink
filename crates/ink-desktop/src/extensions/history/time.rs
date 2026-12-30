use crate::settings::{t, tf};
use rune::LocalTime;

pub(crate) fn local(ms: u64) -> Option<LocalTime> {
    if ms == 0 {
        return None;
    }
    Some(LocalTime::at(ms.try_into().ok()?))
}

pub(crate) fn date(ms: u64) -> Option<rune_kit::DateValue> {
    let at = local(ms)?;
    rune_kit::DateValue::new(at.year, at.month as u8, at.day as u8)
}

pub(crate) fn day(ms: u64) -> String {
    let Some(at) = local(ms) else {
        return t("Unknown date").into();
    };
    if let Some((then, today)) = date(ms).zip(date(crate::requests::now())) {
        match then.days_until(today) {
            0 => return t("Today").into(),
            1 => return t("Yesterday").into(),
            _ => {}
        }
    }
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    tf(
        "{0} {1} {2}",
        &[
            &at.day.to_string(),
            t(months[at.month as usize - 1]),
            &at.year.to_string(),
        ],
    )
}

pub(crate) fn clock(ms: u64) -> String {
    local(ms).map_or_else(
        || t("Time unknown").into(),
        |at| format!("{:02}:{:02}", at.hour, at.minute),
    )
}

pub(crate) fn precise(ms: u64) -> String {
    let Some(at) = local(ms) else {
        return t("Time unknown").into();
    };
    let minutes = at.offset.unsigned_abs() / 60;
    let sign = if at.offset < 0 { '-' } else { '+' };
    format!(
        "{:02}:{:02}:{:02} UTC{sign}{:02}:{:02}",
        at.hour,
        at.minute,
        at.second,
        minutes / 60,
        minutes % 60
    )
}
