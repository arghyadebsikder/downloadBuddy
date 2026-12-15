//! "Start my queue at 01:00, stop at 07:00, then sleep": timed rules for the queue.
use chrono::{Datelike, Duration, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FinishAction {
    #[default]
    Nothing,
    Quit,
    Sleep,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Schedule {
    pub enabled: bool,
    /// "HH:MM", local time.
    pub start: String,
    pub stop: Option<String>,
    /// Days the rule starts on: 0 = Monday ... 6 = Sunday.
    pub days: Vec<u8>,
    pub on_finish: FinishAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start(FinishAction),
    Stop,
}

pub fn parse_time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").ok()
}

/// What happens in the time after `last`, up to and including `now`.
pub fn due(rules: &[Schedule], last: NaiveDateTime, now: NaiveDateTime) -> Vec<Action> {
    let mut out: Vec<(NaiveDateTime, Action)> = vec![];
    for r in rules.iter().filter(|r| r.enabled) {
        let Some(start) = parse_time(&r.start) else {
            continue;
        };
        let stop = r.stop.as_deref().and_then(parse_time);
        // A rule that began yesterday can still have to stop today.
        for date in [now.date() - Duration::days(1), now.date()] {
            if !r
                .days
                .contains(&(date.weekday().num_days_from_monday() as u8))
            {
                continue;
            }
            let at = date.and_time(start);
            if at > last && at <= now {
                out.push((at, Action::Start(r.on_finish)));
            }
            if let Some(stop) = stop {
                let mut at = date.and_time(stop);
                if stop <= start {
                    at += Duration::days(1); // overnight
                }
                if at > last && at <= now {
                    out.push((at, Action::Stop));
                }
            }
        }
    }
    out.sort_by_key(|(at, _)| *at);
    out.into_iter().map(|(_, a)| a).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn rule(start: &str, stop: Option<&str>, days: &[u8]) -> Schedule {
        Schedule {
            enabled: true,
            start: start.into(),
            stop: stop.map(Into::into),
            days: days.to_vec(),
            on_finish: FinishAction::Sleep,
        }
    }

    #[test]
    fn fires_once_when_the_time_is_crossed() {
        // 2026-12-14 is a Monday.
        let r = [rule("01:00", None, &[0])];
        let start = vec![Action::Start(FinishAction::Sleep)];
        assert_eq!(due(&r, t("2026-12-14 00:59"), t("2026-12-14 01:00")), start);
        assert_eq!(
            due(&r, t("2026-12-14 01:00"), t("2026-12-14 01:01")),
            vec![]
        );
        assert_eq!(
            due(&r, t("2026-12-15 00:59"), t("2026-12-15 01:00")),
            vec![],
            "not on Tuesday"
        );
    }

    #[test]
    fn overnight_rules_stop_the_next_day() {
        let r = [rule("23:00", Some("06:00"), &[0])];
        assert_eq!(
            due(&r, t("2026-12-15 05:59"), t("2026-12-15 06:00")),
            vec![Action::Stop]
        );
        assert_eq!(
            due(&r, t("2026-12-14 05:59"), t("2026-12-14 06:00")),
            vec![],
            "Sunday had no start"
        );
    }

    #[test]
    fn disabled_or_broken_rules_do_nothing() {
        let mut r = rule("01:00", None, &[0]);
        r.enabled = false;
        assert_eq!(
            due(&[r], t("2026-12-14 00:00"), t("2026-12-14 02:00")),
            vec![]
        );
        assert_eq!(
            due(
                &[rule("25:00", None, &[0])],
                t("2026-12-14 00:00"),
                t("2026-12-14 02:00")
            ),
            vec![]
        );
    }
}
