//! Settings › Map's USAGE (§885): a MapTiler account's requests this
//! billing period, read with the user's service token, against the
//! limit of the plan the user says they're on (Free until they pick).
//! The token goes from the field to the credential store on Save, once
//! MapTiler has taken it; nothing hands it back.

use greycard_map::{Counted, Kept as KeptIn, Provider, Secret, USAGE_TOKEN, Usage};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::LIVE;
use crate::{App, MapSettings, MapUsageRow, MenuOption, tr};

/// MapTiler's published monthly requests for its Free and Flex plans.
const FREE_LIMIT: u64 = 100_000;
const FLEX_LIMIT: u64 = 500_000;
/// Figures this new are shown again rather than read again.
const FRESH_SECS: u64 = 5 * 60;
/// Under this much of the limit left, the figure and the bar turn red.
const LOW: f64 = 0.10;

/// The usage as last read, and what came of asking.
#[derive(Default)]
pub(super) struct Meter {
    /// The figures, and when they were read (seconds since the epoch).
    read: Option<(Usage, u64)>,
    /// MapTiler is being asked.
    checking: bool,
    /// The kept token's trouble when last asked.
    trouble: Trouble,
    /// What Save said of a token turned down.
    error: String,
    /// What the last remove said.
    note: String,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
enum Trouble {
    #[default]
    None,
    Refused,
    Offline,
}

pub(super) fn install(app: &App) {
    let g = app.global::<MapSettings>();
    let weak = app.as_weak();
    g.on_token_saved(move |typed| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let Some(token) = Secret::new(&typed) else {
            return;
        };
        drop(typed);
        LIVE.with(|l| {
            let m = &mut l.borrow_mut().meter;
            m.error.clear();
            m.note.clear();
        });
        ask(&app, token, true);
    });
    let weak = app.as_weak();
    g.on_token_edited(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let had = LIVE.with(|l| !std::mem::take(&mut l.borrow_mut().meter.error).is_empty());
        if had {
            show(&app);
        }
    });
    let weak = app.as_weak();
    g.on_token_forgotten(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let note = match LIVE.with(|l| l.borrow().keys.forget(USAGE_TOKEN)) {
            // Settings › Map › Usage: the service token taken off this computer
            Ok(()) => tr!("Service token removed."),
            Err(e) => {
                let e = greycard_map::redact(&e.to_string());
                tracing::warn!("map usage: {e}");
                // Settings › Map: the key could not be taken off this computer
                tr!("The key could not be removed: {why}", why = e)
            }
        };
        LIVE.with(|l| {
            let m = &mut l.borrow_mut().meter;
            *m = Meter::default();
            m.note = note;
        });
        app.global::<MapSettings>().set_token_replacing(false);
        show(&app);
    });
    let weak = app.as_weak();
    g.on_usage_wanted(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let fresh = LIVE.with(|l| {
            let m = &l.borrow().meter;
            m.checking
                || m.trouble == Trouble::Refused
                || m.read
                    .as_ref()
                    .is_some_and(|(_, at)| now().saturating_sub(*at) < FRESH_SECS)
        });
        if !fresh {
            refresh(&app);
        }
    });
    let weak = app.as_weak();
    g.on_usage_refreshed(move || {
        if let Some(app) = weak.upgrade() {
            refresh(&app);
        }
    });
    let weak = app.as_weak();
    g.on_plan_chosen(move |plan| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let g = app.global::<MapSettings>();
        match plan.as_str() {
            "free" | "flex" => {
                keep_plan(&plan, None);
                g.set_plan_editing(false);
            }
            "custom" => {
                let limit = LIVE.with(|l| l.borrow().kept.plan_limit);
                g.set_plan_limit_typed(
                    if limit > 0 {
                        grouped(limit)
                    } else {
                        String::new()
                    }
                    .into(),
                );
                g.set_plan_limit_error("".into());
                g.set_plan_editing(true);
            }
            _ => {}
        }
        show(&app);
    });
    let weak = app.as_weak();
    g.on_plan_limit_set(move || {
        let Some(app) = weak.upgrade() else {
            return;
        };
        let g = app.global::<MapSettings>();
        match limit_typed(&g.get_plan_limit_typed()) {
            Some(n) => {
                keep_plan("custom", Some(n));
                g.set_plan_limit_error("".into());
                g.set_plan_editing(false);
            }
            None => g.set_plan_limit_error(
                // Settings › Map › Usage: the custom limit typed isn't a count
                tr!("Enter a number of requests above 0.").into(),
            ),
        }
        show(&app);
    });
}

/// The service token taken off this computer, with the figures read
/// with it, as MapTiler's API key is removed: whether there was one.
pub(super) fn forget_token() -> greycard_map::Result<bool> {
    if LIVE
        .with(|l| l.borrow().keys.kept_in(USAGE_TOKEN))
        .is_none()
    {
        return Ok(false);
    }
    LIVE.with(|l| l.borrow().keys.forget(USAGE_TOKEN))?;
    LIVE.with(|l| l.borrow_mut().meter = Meter::default());
    Ok(true)
}

/// The plan, and a Custom plan's limit, kept for the next run.
fn keep_plan(plan: &str, limit: Option<u64>) {
    LIVE.with(|l| {
        let mut l = l.borrow_mut();
        l.kept.plan = plan.to_string();
        if let Some(n) = limit {
            l.kept.plan_limit = n;
        }
    });
    crate::settings::Settings::change(|s| {
        s.map.plan = plan.to_string();
        if let Some(n) = limit {
            s.map.plan_limit = n;
        }
    });
}

/// A custom limit as typed: a whole number above 0, its thousands
/// marked or not.
fn limit_typed(typed: &str) -> Option<u64> {
    let digits: String = typed
        .trim()
        .chars()
        .filter(|c| !matches!(c, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}' | '\''))
        .collect();
    digits.parse::<u64>().ok().filter(|&n| n > 0)
}

/// The kept token's figures read again.
fn refresh(app: &App) {
    let token = LIVE.with(|l| l.borrow().keys.get_for_check(USAGE_TOKEN));
    if let Some(token) = token {
        ask(app, token, false);
    }
}

/// MapTiler asked for the usage with `token`; `saving` it from the
/// field, which keeps it only if MapTiler takes it or can't be reached.
fn ask(app: &App, token: Secret, saving: bool) {
    LIVE.with(|l| l.borrow_mut().meter.checking = true);
    show(app);
    if cfg!(test) {
        // No network in a test: the answer a test set, at once.
        let counted = TEST_ANSWER.with(|a| a.borrow().clone());
        answered(app, counted, token, saving);
        return;
    }
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let counted = greycard_map::maptiler_usage(&token);
        let _ = weak.upgrade_in_event_loop(move |app| answered(&app, counted, token, saving));
    });
}

thread_local! {
    /// What MapTiler answers in a test.
    static TEST_ANSWER: std::cell::RefCell<Counted> =
        std::cell::RefCell::new(Counted::Failed("no network in a test".into()));
}

fn answered(app: &App, counted: Counted, token: Secret, saving: bool) {
    let g = app.global::<MapSettings>();
    let keep = saving && !matches!(counted, Counted::Refused);
    if keep {
        let kept = LIVE.with(|l| l.borrow().keys.set(USAGE_TOKEN, &token));
        if let Err(e) = kept {
            let e = greycard_map::redact(&e.to_string());
            tracing::warn!("map usage: {e}");
        }
        // The field let go of the token once it is kept.
        g.set_token_typed("".into());
        g.set_token_replacing(false);
    }
    drop(token);
    LIVE.with(|l| {
        let m = &mut l.borrow_mut().meter;
        m.checking = false;
        match counted {
            Counted::Counted(usage) => {
                m.read = Some((usage, now()));
                m.trouble = Trouble::None;
            }
            Counted::Refused if saving => {
                // Settings › Map › Usage: MapTiler turned the token typed down
                m.error = tr!("MapTiler didn't accept this service token.");
            }
            Counted::Refused => {
                m.read = None;
                m.trouble = Trouble::Refused;
            }
            Counted::Failed(why) => {
                tracing::info!("map usage: {why}");
                m.trouble = Trouble::Offline;
            }
        }
    });
    show(app);
}

/// The section as the meter and the plan say.
pub(super) fn show(app: &App) {
    let g = app.global::<MapSettings>();
    let kept = match LIVE.with(|l| l.borrow().keys.kept_in(USAGE_TOKEN)) {
        Some(KeptIn::Store) => "store",
        Some(KeptIn::Session) => "session",
        None => "",
    };
    g.set_token_kept(kept.into());
    let (plan, custom) = LIVE.with(|l| {
        let k = &l.borrow().kept;
        (k.plan.clone(), k.plan_limit)
    });
    let plan = Plan::of(&plan, custom);
    g.set_plan(plan.key().into());
    g.set_plan_words(plan.button().into());
    g.set_plan_options(ModelRc::new(VecModel::from(
        [Plan::Free { picked: true }, Plan::Flex]
            .map(|p| MenuOption {
                key: p.key().into(),
                label: p.menu().into(),
            })
            .to_vec(),
    )));
    let now = now();
    let today = chrono::Local::now().date_naive();
    LIVE.with(|l| {
        let m = &l.borrow().meter;
        g.set_usage_checking(m.checking);
        g.set_token_error(m.error.clone().into());
        g.set_token_note(m.note.clone().into());
        // Figures from a period that has ended are no use.
        let read = m.read.as_ref().filter(|(u, _)| {
            m.trouble != Trouble::Offline || day(&u.until).is_none_or(|last| last >= today)
        });
        let trouble = match m.trouble {
            Trouble::None => "",
            Trouble::Refused => "refused",
            Trouble::Offline => "offline",
        };
        g.set_usage_trouble(if kept.is_empty() { "" } else { trouble }.into());
        g.set_usage_trouble_words(
            match (m.trouble, &m.read, read) {
                (Trouble::None, ..) => String::new(),
                // Settings › Map › Usage: a kept token MapTiler no longer takes
                (Trouble::Refused, ..) => tr!("MapTiler didn't accept this service token."),
                (Trouble::Offline, _, Some((_, at))) => {
                    // Settings › Map › Usage: offline, the figures last read shown with their date
                    tr!(
                        "Can't reach MapTiler. Showing usage from {date}.",
                        date = date_words(local_day(*at))
                    )
                }
                // Settings › Map › Usage: offline, and the period the figures were from is over
                (Trouble::Offline, Some(_), None) => {
                    tr!("Can't reach MapTiler to check the new billing period.")
                }
                // Settings › Map › Usage: offline, with no figures yet
                (Trouble::Offline, None, None) => tr!("Can't reach MapTiler."),
            }
            .into(),
        );
        let Some((usage, at)) = read else {
            g.set_usage_has(false);
            return;
        };
        let s = Shown::of(usage, &plan, today, now, *at);
        g.set_usage_has(true);
        g.set_usage_left(s.left as f32);
        g.set_usage_pace(s.pace as f32);
        g.set_usage_low(s.low);
        g.set_usage_headline(s.headline.into());
        g.set_usage_used(s.used.into());
        g.set_usage_resets(s.resets.into());
        g.set_usage_split(s.split.into());
        g.set_usage_warning(s.warning.into());
        g.set_usage_label(s.label.into());
        let rows = |r: Vec<(String, String)>| {
            ModelRc::new(VecModel::from(
                r.into_iter()
                    .map(|(label, value)| MapUsageRow {
                        label: label.into(),
                        value: value.into(),
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        g.set_usage_rows(rows(s.rows));
        g.set_usage_more(rows(s.more));
    });
}

/// Whether the section shows for `provider`: MapTiler chosen, its API
/// key kept and not turned down.
pub(super) fn shown_for(provider: Option<&Provider>, key_kept: bool, refused: bool) -> bool {
    provider.is_some_and(|p| p.id == "maptiler") && key_kept && !refused
}

/// The plan usage counts against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    /// Picked, or assumed until the user picks.
    Free {
        picked: bool,
    },
    Flex,
    Custom(u64),
}

impl Plan {
    fn of(kept: &str, custom: u64) -> Plan {
        match kept {
            "free" => Plan::Free { picked: true },
            "flex" => Plan::Flex,
            "custom" if custom > 0 => Plan::Custom(custom),
            _ => Plan::Free { picked: false },
        }
    }

    fn limit(self) -> u64 {
        match self {
            Plan::Free { .. } => FREE_LIMIT,
            Plan::Flex => FLEX_LIMIT,
            Plan::Custom(n) => n,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Plan::Free { .. } => "free",
            Plan::Flex => "flex",
            Plan::Custom(_) => "custom",
        }
    }

    /// The plan button's words.
    fn button(self) -> String {
        let limit = grouped(self.limit());
        match self {
            // Settings › Map › Usage: the plan button, the Free plan and its monthly requests
            Plan::Free { .. } => tr!("Free plan · {limit}", limit = limit),
            // Settings › Map › Usage: the plan button, the Flex plan and its monthly requests
            Plan::Flex => tr!("Flex plan · {limit}", limit = limit),
            // Settings › Map › Usage: the plan button, the user's own monthly limit
            Plan::Custom(_) => tr!("Custom · {limit}", limit = limit),
        }
    }

    /// The plan menu's row for it.
    fn menu(self) -> String {
        let limit = grouped(self.limit());
        match self {
            // Settings › Map › Usage: the plan menu's row for the Free plan
            Plan::Free { .. } => tr!("Free plan · {limit} requests", limit = limit),
            // Settings › Map › Usage: the plan menu's row for the Flex plan
            Plan::Flex => tr!("Flex plan · {limit} requests", limit = limit),
            Plan::Custom(_) => self.button(),
        }
    }

    /// The detail card's Plan row.
    fn card(self) -> String {
        match self {
            // Settings › Map › Usage: the detail card's plan, assumed as none was picked
            Plan::Free { picked: false } => tr!("Free (default)"),
            // Settings › Map › Usage: the detail card's plan
            Plan::Free { picked: true } => tr!("Free"),
            // Settings › Map › Usage: the detail card's plan
            Plan::Flex => tr!("Flex"),
            // Settings › Map › Usage: the detail card's plan
            Plan::Custom(_) => tr!("Custom"),
        }
    }

    /// What happens past the limit.
    fn warning(self, resets: &str) -> String {
        match self {
            // Settings › Map › Usage: the Free plan near its limit
            Plan::Free { .. } => tr!(
                "At the limit, maps from MapTiler stop loading until {date}. Built-in map and Free maps keep working.",
                date = resets
            ),
            // Settings › Map › Usage: the Flex plan near or past its limit
            Plan::Flex => {
                tr!("Past the limit, MapTiler charges for extra requests at its published rates.")
            }
            // Settings › Map › Usage: a Custom plan near or past its limit
            Plan::Custom(_) => tr!(
                "Past your limit, MapTiler may charge for extra requests or stop loading maps, depending on your plan."
            ),
        }
    }
}

/// The figures as the section shows them.
#[derive(Debug)]
struct Shown {
    left: f64,
    pace: f64,
    low: bool,
    headline: String,
    used: String,
    resets: String,
    split: String,
    warning: String,
    label: String,
    rows: Vec<(String, String)>,
    more: Vec<(String, String)>,
}

impl Shown {
    /// `usage` against `plan`'s limit, on `today` at `now`, the figures
    /// read at `at`.
    fn of(usage: &Usage, plan: &Plan, today: chrono::NaiveDate, now: u64, at: u64) -> Shown {
        let limit = plan.limit();
        let left = 1.0 - usage.requests as f64 / limit as f64;
        let over = usage.requests.saturating_sub(limit);
        // Whole percents left, rounded down so the figure never says more
        // is left than is.
        let pct = (left.max(0.0) * 100.0).floor() as u64;
        // `until` is the period's last day: the count starts again the
        // day after.
        let (since, until) = (
            day(&usage.since),
            day(&usage.until).and_then(|d| d.succ_opt()),
        );
        let pace = match (since, until) {
            (Some(s), Some(u)) if u > s => {
                let start = s.and_hms_opt(0, 0, 0).map(|t| t.and_utc().timestamp());
                let end = u.and_hms_opt(0, 0, 0).map(|t| t.and_utc().timestamp());
                match (start, end) {
                    (Some(a), Some(b)) => {
                        1.0 - ((now as f64 - a as f64) / (b - a) as f64).clamp(0.0, 1.0)
                    }
                    _ => 1.0,
                }
            }
            _ => 1.0,
        };
        let resets = until.map(date_words).unwrap_or_default();
        let headline = if over > 0 {
            // Settings › Map › Usage: requests past the plan's limit
            tr!("{n} over", n = grouped(over))
        } else {
            // Settings › Map › Usage: the share of the limit left
            tr!("{}% left", pct)
        };
        // Settings › Map › Usage: the requests made, of the plan's limit
        let used = tr!(
            "{used} of {limit} requests",
            used = grouped(usage.requests),
            limit = grouped(limit)
        );
        let split = format!(
            "{} · {}",
            // Settings › Map › Usage: map tiles asked for this period
            tr!(
                "{tiles} map tile" | "{tiles} map tiles" % usage.tiles,
                tiles = grouped(usage.tiles)
            ),
            // Settings › Map › Usage: place names looked up this period
            tr!(
                "{places} place lookup" | "{places} place lookups" % usage.places,
                places = grouped(usage.places)
            )
        );
        let low = left < LOW;
        let label = if over > 0 {
            // Settings › Map › Usage: the bar, to a screen reader, past the limit
            tr!(
                "MapTiler requests: {n} over your limit, resets {date}",
                n = grouped(over),
                date = resets.clone()
            )
        } else {
            // Settings › Map › Usage: the bar, to a screen reader
            tr!(
                "MapTiler requests: {pct}% left, resets {date}",
                pct = pct,
                date = resets.clone()
            )
        };
        let days = until.map(|u| (u - today).num_days());
        let in_days = match days {
            // Settings › Map › Usage: the detail card, the period ends today
            Some(..=0) => tr!("today"),
            // Settings › Map › Usage: the detail card, the period ends tomorrow
            Some(1) => tr!("tomorrow"),
            // Settings › Map › Usage: the detail card, days to the period's end
            Some(n) => tr!("in {n} day" | "in {n} days" % n),
            None => String::new(),
        };
        let ago = now.saturating_sub(at);
        let updated = match ago {
            // Settings › Map › Usage: the detail card, the figures read under a minute ago
            0..60 => tr!("Just now"),
            // Settings › Map › Usage: the detail card, minutes since the figures were read
            60..3600 => tr!("{n} min ago", n = ago / 60),
            // Settings › Map › Usage: the detail card, hours since the figures were read
            3600..86_400 => tr!("{n} h ago", n = ago / 3600),
            _ => date_words(local_day(at)),
        };
        let rows = vec![
            // Settings › Map › Usage: the detail card's rows
            (tr!("Plan"), plan.card()),
            (tr!("Used"), used.clone()),
            (
                tr!("Left"),
                if over > 0 {
                    headline.clone()
                } else {
                    format!("{pct}%")
                },
            ),
            (
                // Settings › Map › Usage: the detail card, what would be left at an even pace
                tr!("Even pace"),
                tr!("{}% left by now", (pace * 100.0).floor() as u64),
            ),
            (
                // Settings › Map › Usage: the detail card, when the period ends
                tr!("Resets"),
                format!("{resets} · {in_days}"),
            ),
        ];
        let more = vec![
            // Settings › Map › Usage: the detail card's rows
            (tr!("Map tiles"), grouped(usage.tiles)),
            (tr!("Place lookups"), grouped(usage.places)),
            (tr!("Updated"), updated),
        ];
        Shown {
            left: left.clamp(0.0, 1.0),
            pace,
            low,
            warning: if low {
                plan.warning(&resets)
            } else {
                String::new()
            },
            headline,
            used,
            resets: if resets.is_empty() {
                String::new()
            } else {
                // Settings › Map › Usage: the day the period's count starts again
                tr!("Resets {date}", date = resets)
            },
            split,
            label,
            rows,
            more,
        }
    }
}

/// "100,000" for 100000.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn day(s: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// "9 January".
fn date_words(d: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let month = crate::panel::filter_columns::month_name(&d.format("%Y-%m").to_string());
    // Settings › Map › Usage: a day of the year, as "9 January"
    tr!("{day} {month}", day = d.day(), month = month)
}

fn local_day(secs: u64) -> chrono::NaiveDate {
    chrono::DateTime::from_timestamp(i64::try_from(secs).unwrap_or(0), 0)
        .map(|t| t.with_timezone(&chrono::Local).date_naive())
        .unwrap_or_default()
}

fn now() -> u64 {
    crate::panel::history::now()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{click, folder, state_for, window};
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
    use slint::platform::WindowEvent;
    use std::time::Duration;

    fn usage(requests: u64) -> Usage {
        Usage {
            since: "2026-12-09".into(),
            until: "2027-01-08".into(),
            requests,
            tiles: requests.saturating_sub(17),
            places: 17.min(requests),
        }
    }

    fn on(y: i32, m: u32, d: u32) -> (chrono::NaiveDate, u64) {
        let day = chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let secs = day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() as u64;
        (day, secs)
    }

    #[test]
    fn numbers_are_grouped_by_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(100_000), "100,000");
        assert_eq!(grouped(2_000_000), "2,000,000");
        assert_eq!(limit_typed(" 2,000,000 "), Some(2_000_000));
        assert_eq!(limit_typed("0"), None);
        assert_eq!(limit_typed(""), None);
        assert_eq!(limit_typed("lots"), None);
    }

    #[test]
    fn the_bar_counts_what_is_left_of_the_plan_s_limit() {
        // Day 4 of 31: about 90% would be left at an even pace.
        let (today, now) = on(2026, 12, 12);
        let free = Plan::of("", 0);
        let s = Shown::of(&usage(2_778), &free, today, now, now);
        assert_eq!(s.headline, "97% left");
        assert_eq!(s.used, "2,778 of 100,000 requests");
        assert_eq!(s.resets, "Resets 9 January");
        assert_eq!(s.split, "2,761 map tiles · 17 place lookups");
        assert!(!s.low && s.warning.is_empty());
        assert!((s.pace - (1.0 - 3.0 / 31.0)).abs() < 1e-9, "{}", s.pace);
        assert_eq!(s.rows[0].1, "Free (default)");
        assert_eq!(s.rows[4].1, "9 January · in 28 days");
        assert_eq!(s.more[2].1, "Just now");
        // Running low on Free: red, and what happens at the limit.
        let s = Shown::of(&usage(92_140), &free, today, now, now - 600);
        assert_eq!(s.headline, "7% left");
        assert!(s.low);
        assert!(s.warning.contains("stop loading until 9 January"));
        assert_eq!(s.more[2].1, "10 min ago");
        // Past a Flex plan's limit: by how much, never a negative share.
        let s = Shown::of(&usage(512_300), &Plan::of("flex", 0), today, now, now);
        assert_eq!(s.headline, "12,300 over");
        assert_eq!(s.left, 0.0);
        assert!(s.warning.contains("charges for extra requests"));
        assert!(s.label.contains("12,300 over your limit"));
        // A custom limit, and one never given counted as Free.
        let s = Shown::of(
            &usage(2_778),
            &Plan::of("custom", 2_000_000),
            today,
            now,
            now,
        );
        assert_eq!(s.headline, "99% left");
        assert_eq!(Plan::of("custom", 0), Plan::Free { picked: false });
        assert_eq!(Plan::of("custom", 5).button(), "Custom · 5");
    }

    /// Settings › Map with MapTiler's key and a token kept and the
    /// figures read: the bar's middle and its left end, in the window.
    fn bar_up(app: &App) -> ((f32, f32), (f32, f32)) {
        let g = app.global::<MapSettings>();
        g.invoke_tiles_chosen("maptiler".into());
        if g.get_asking() != "" {
            g.invoke_consent_agreed();
        }
        g.set_key_typed("key".into());
        g.invoke_key_saved(g.get_key_typed());
        TEST_ANSWER.with(|a| *a.borrow_mut() = Counted::Counted(usage(2_778)));
        g.set_token_typed("good".into());
        g.invoke_token_saved(g.get_token_typed());
        app.invoke_settings_asked();
        app.set_settings_category("Map".into());
        slint::platform::update_timers_and_animations();
        let bar = ElementHandle::find_by_accessible_label(app, &g.get_usage_label())
            .find(|e| e.size().width > 0.0)
            .expect("the usage bar");
        let (at, size) = (bar.absolute_position(), bar.size());
        let y = at.y + size.height / 2.0;
        ((at.x + size.width / 2.0, y), (at.x + 4.0, y))
    }

    /// The middle of the detail card's last line, which is wholly in
    /// the window and clear of the bar.
    fn card_foot(app: &App) -> (f32, f32) {
        let foot = ElementHandle::find_by_accessible_label(
            app,
            "Counts every key on your MapTiler account.",
        )
        .find(|e| e.size().width > 0.0)
        .expect("the card's foot");
        let (at, size) = (foot.absolute_position(), foot.size());
        let window = app.window().size().to_logical(app.window().scale_factor());
        assert!(
            at.y >= 0.0 && at.y + size.height <= window.height,
            "the card in the window: {at:?} {size:?} {window:?}"
        );
        (at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    fn move_to(app: &App, (x, y): (f32, f32)) {
        app.window().dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(x, y),
        });
        slint::platform::update_timers_and_animations();
    }

    fn wait(ms: u64) {
        mock_elapsed_time(Duration::from_millis(ms));
        slint::platform::update_timers_and_animations();
    }

    #[test]
    fn the_detail_card_follows_the_pointer_and_a_click_pins_it() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        let (mid, left) = bar_up(&app);
        // The window's corner: off the bar and the card, wherever it stands.
        let away = (2.0, 2.0);
        let card = || g.get_usage_card();
        // Resting on the bar brings it up; moving along the bar keeps it.
        move_to(&app, mid);
        assert!(!card());
        wait(500);
        assert!(card(), "up after a rest");
        for step in 0..8 {
            move_to(&app, (left.0 + step as f32 * 20.0, mid.1));
            wait(150);
            assert!(card(), "kept while moving along the bar, step {step}");
        }
        move_to(&app, away);
        assert!(!card(), "down off the bar");
        // A click pins it: off the bar it stays.
        move_to(&app, mid);
        click(&app, mid.0, mid.1);
        assert!(card(), "up on a click");
        move_to(&app, away);
        wait(500);
        assert!(card(), "pinned off the bar");
        // A click on the pinned bar puts it down, and resting there
        // doesn't bring it back.
        move_to(&app, mid);
        click(&app, mid.0, mid.1);
        assert!(!card(), "down on a second click");
        wait(1000);
        move_to(&app, left);
        wait(1000);
        assert!(!card(), "held off while the pointer stays");
        // Off the bar and back: as before.
        move_to(&app, away);
        move_to(&app, mid);
        wait(500);
        assert!(card(), "up again after leaving and coming back");
        // Pinned, a click inside the card leaves it up; one anywhere
        // else off it puts it down.
        click(&app, mid.0, mid.1);
        let inside = card_foot(&app);
        move_to(&app, inside);
        click(&app, inside.0, inside.1);
        assert!(card(), "a click inside the card leaves it up");
        click(&app, away.0, away.1);
        assert!(!card(), "a click off the card puts it down");
        // Not held off: back on the bar, a rest brings it up.
        move_to(&app, mid);
        wait(500);
        assert!(card(), "up after a click elsewhere");
        move_to(&app, away);
        // Pinned, then another category and back: gone.
        click(&app, mid.0, mid.1);
        move_to(&app, away);
        assert!(card());
        app.set_settings_category("Interface".into());
        slint::platform::update_timers_and_animations();
        app.set_settings_category("Map".into());
        slint::platform::update_timers_and_animations();
        assert!(!card(), "a category left takes the card down");
        // Pinned, then another provider and back: gone too.
        let (mid, _) = bar_up(&app);
        move_to(&app, mid);
        click(&app, mid.0, mid.1);
        assert!(card());
        g.invoke_tiles_chosen("free".into());
        if g.get_asking() != "" {
            g.invoke_consent_agreed();
        }
        slint::platform::update_timers_and_animations();
        assert!(!g.get_usage_shown());
        g.invoke_tiles_chosen("maptiler".into());
        if g.get_asking() != "" {
            g.invoke_consent_agreed();
        }
        slint::platform::update_timers_and_animations();
        assert!(!card(), "another provider takes the card down");
    }

    #[test]
    fn the_token_goes_with_maptiler_s_key() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        bar_up(&app);
        assert_eq!(g.get_token_kept(), "store");
        g.invoke_key_forgotten();
        assert_eq!(g.get_key_kept(), "");
        assert_eq!(g.get_token_kept(), "");
        assert!(!g.get_usage_has());
        assert_eq!(g.get_key_note(), "API key and service token removed.");
        // A key back, with no token: the key alone goes, as before.
        g.set_key_typed("key".into());
        g.invoke_key_saved(g.get_key_typed());
        g.invoke_key_forgotten();
        assert_eq!(g.get_key_note(), "Removed.");
    }

    #[test]
    fn a_token_is_kept_once_maptiler_takes_it() {
        let app = window(1);
        let (_state, _worker) = state_for(&app, folder(1));
        let g = app.global::<MapSettings>();
        // Turned down on Save: not kept, the field keeps it to fix.
        TEST_ANSWER.with(|a| *a.borrow_mut() = Counted::Refused);
        g.set_token_typed("bad".into());
        g.invoke_token_saved(g.get_token_typed());
        assert_eq!(g.get_token_kept(), "");
        assert_eq!(g.get_token_typed(), "bad");
        assert!(g.get_token_error().contains("didn't accept"));
        // Typing again takes the complaint away.
        g.invoke_token_edited();
        assert_eq!(g.get_token_error(), "");
        // Taken: kept, the field let go of, the figures up.
        TEST_ANSWER.with(|a| *a.borrow_mut() = Counted::Counted(usage(2_778)));
        g.set_token_typed("good".into());
        g.invoke_token_saved(g.get_token_typed());
        assert_eq!(g.get_token_kept(), "store");
        assert_eq!(g.get_token_typed(), "");
        assert_eq!(g.get_token_error(), "");
        assert!(g.get_usage_has());
        assert_eq!(g.get_usage_used(), "2,778 of 100,000 requests");
        // Offline later: the figures stay, dated.
        TEST_ANSWER.with(|a| *a.borrow_mut() = Counted::Failed("down".into()));
        g.invoke_usage_refreshed();
        assert_eq!(g.get_usage_trouble(), "offline");
        assert!(g.get_usage_has());
        assert!(
            g.get_usage_trouble_words()
                .starts_with("Can't reach MapTiler. Showing usage from")
        );
        // Turned down later: no bar.
        TEST_ANSWER.with(|a| *a.borrow_mut() = Counted::Refused);
        g.invoke_usage_refreshed();
        assert_eq!(g.get_usage_trouble(), "refused");
        assert!(!g.get_usage_has());
        // A plan picked, and a custom limit kept across a remove.
        TEST_ANSWER.with(|a| *a.borrow_mut() = Counted::Counted(usage(2_778)));
        g.invoke_usage_refreshed();
        g.invoke_plan_chosen("flex".into());
        assert_eq!(g.get_plan(), "flex");
        assert_eq!(g.get_usage_used(), "2,778 of 500,000 requests");
        g.invoke_plan_chosen("custom".into());
        assert!(g.get_plan_editing());
        g.set_plan_limit_typed("0".into());
        g.invoke_plan_limit_set();
        assert!(g.get_plan_editing());
        assert_ne!(g.get_plan_limit_error(), "");
        g.set_plan_limit_typed("2,000,000".into());
        g.invoke_plan_limit_set();
        assert!(!g.get_plan_editing());
        assert_eq!(g.get_plan_words(), "Custom · 2,000,000");
        g.invoke_token_forgotten();
        assert_eq!(g.get_token_kept(), "");
        assert!(!g.get_usage_has());
        assert_eq!(g.get_token_note(), "Service token removed.");
        assert_eq!(LIVE.with(|l| l.borrow().kept.plan_limit), 2_000_000);
    }
}
