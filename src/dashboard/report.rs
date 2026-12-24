//! The white-label weekly client report, shared by the app page, the public link and the email.

use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use time::macros::format_description;
use time::{Date, Duration, OffsetDateTime};

use super::cards::tone;
use super::insight::times;
use super::schedule::{self, Schedule};
use super::{Ctx, Opt, blocking, group, load, money, plural, usd};
use crate::app::AppState;
use crate::auth::Account;
use crate::channel::source_name;
use crate::chart::esc;
use crate::icons;
use crate::onboarding::render;
use crate::settings::{self, Brand};
use crate::sites::{self, Site};
use crate::stats::{BreakdownRow, DayPoint, Dimension, Period, Report, Totals, sort_rows};

mod build;
mod kpis;
mod pages;

pub(crate) use build::view;
#[cfg(test)]
use build::{chart, initials, tint};
pub(crate) use kpis::{best_page, headline, kpis, not_paying, subline, working};
use kpis::{pct, per_visitor, row, whole};

pub use pages::{page, save_note, save_schedule, save_segment, send_now, shared};

/// Sources listed before the rest fold into "Other sites".
const SOURCE_ROWS: usize = 7;
const PAGE_ROWS: usize = 6;
/// Under this many visitors a row is a small sample and stays out of the insights.
const SMALL: u64 = 30;
const DEFAULT_ACCENT: &str = "#E8471C";
const WEEKS_LISTED: i64 = 12;
const NOTE_MAX: usize = 2000;
/// Manual "send now" emails per site per hour, so the form cannot be used to send mail in bulk.
const SENDS_PER_HOUR: u32 = 5;

/// Monday of the week holding `d`.
pub(crate) fn week_start(d: Date) -> Date {
    d - Duration::days(d.weekday().number_days_from_monday().into())
}

/// Monday of the last full week before the one holding `today`.
pub(crate) fn last_week(today: Date) -> Date {
    week_start(today) - Duration::days(7)
}

/// The Monday asked for in `?week=`, else last week; unfinished weeks fall back to last week.
fn pick_week(today: Date, q: Option<&str>) -> Date {
    let last = last_week(today);
    q.and_then(super::daterange::parse_day)
        .map(week_start)
        .filter(|w| *w <= last)
        .unwrap_or(last)
}

pub(crate) fn week_period(monday: Date, tz: &str) -> Period {
    Period {
        from: monday,
        to: monday + Duration::days(6),
        tz: tz.to_string(),
    }
}

/// "Mon Oct 5 to Sun Oct 11, 2026"
pub(crate) fn week_label(monday: Date) -> String {
    let sunday = monday + Duration::days(6);
    let f = format_description!("[weekday repr:short] [month repr:short] [day padding:none]");
    let (a, b) = (
        monday.format(f).unwrap_or_default(),
        sunday.format(f).unwrap_or_default(),
    );
    if monday.year() == sunday.year() {
        format!("{a} to {b}, {}", sunday.year())
    } else {
        format!("{a}, {} to {b}, {}", monday.year(), sunday.year())
    }
}

/// "Oct 5 to Oct 11"
pub(crate) fn week_short(monday: Date) -> String {
    format!(
        "{} to {}",
        super::day(monday),
        super::day(monday + Duration::days(6))
    )
}

fn week_opts(today: Date, current: Date, base: &str) -> Vec<Opt> {
    let last = last_week(today);
    (0..WEEKS_LISTED)
        .map(|i| {
            let w = last - Duration::days(7 * i);
            Opt {
                label: week_short(w),
                href: if i == 0 {
                    base.to_string()
                } else {
                    format!("{base}?week={w}")
                },
                on: w == current,
                count: String::new(),
            }
        })
        .collect()
}

/// Everything the report reads from the event store for one week.
pub(crate) struct Data {
    pub report: Report,
    /// Channel and referrer pairs ("AI|chatgpt.com").
    pub sources: Vec<BreakdownRow>,
    /// Landing pages of the week before, to tell new pages apart.
    pub prev_pages: Vec<BreakdownRow>,
    /// Channels of the week before, for each channel's verdict.
    pub prev_channels: Vec<BreakdownRow>,
}

pub(crate) async fn data(
    state: &AppState,
    period: Period,
    site_id: &str,
    filters: Vec<(&'static str, String)>,
) -> Result<Data, StatusCode> {
    let store = state.events.clone();
    let id = site_id.to_string();
    blocking(move || {
        let f = super::home::filter_of(&*store, &id, &period, &filters)?;
        let prev = period.previous();
        Ok(Data {
            report: store.report_in(&id, &period, &f)?,
            sources: store.breakdown_in(&id, &period, Dimension::ChannelSource, &f)?,
            prev_pages: store.breakdown_in(&id, &prev, Dimension::LandingPage, &f)?,
            prev_channels: store.breakdown_in(&id, &prev, Dimension::Channel, &f)?,
        })
    })
    .await
}

/// How a report is shown: branding, the agency note and the site's attribution settings.
pub(crate) struct Options<'a> {
    pub brand: &'a Brand,
    pub note: &'a str,
    pub model: &'a str,
    pub window_days: i64,
    /// In the app, where an empty note shows a placeholder and can be edited.
    pub editable: bool,
    /// A personal account's weekly email: Virling branded, without agency header or note.
    pub personal: bool,
}

pub struct Kpi {
    pub label: &'static str,
    pub value: String,
    pub change: String,
    /// up, down or quiet; empty without a change.
    pub tone: &'static str,
    pub note: String,
}

/// A source or page row with its share bars.
pub struct Row {
    pub icon: String,
    /// Image path of the icon for email; empty when there is none.
    pub src: String,
    pub name: String,
    pub sub: String,
    pub mono: bool,
    pub visitors: String,
    pub revenue: String,
    pub per_visitor: String,
    /// Per visitor against the average, "2.0x"; empty without an average.
    pub ratio: String,
    pub tone: &'static str,
    pub small: bool,
    /// Visitor and revenue shares, scaled so the largest share fills the bar.
    pub vw: f64,
    pub rw: f64,
}

pub struct Insight {
    pub kind: &'static str,
    /// good, bad or page.
    pub class: &'static str,
    pub icon: String,
    pub src: String,
    pub title: String,
    pub mono: bool,
    pub text: String,
}

/// One day of the revenue chart, for the email's table chart.
pub struct DayBar {
    pub name: &'static str,
    pub date: String,
    pub revenue: String,
    /// Bar height in pixels.
    pub height: u32,
    pub best: bool,
}

pub struct ReportView {
    pub agency: String,
    pub initials: String,
    pub logo: String,
    pub accent: String,
    /// The accent at 32% on white, for email bars.
    pub tint: String,
    pub site: String,
    pub week: String,
    pub week_short: String,
    pub headline: String,
    pub subline: String,
    pub kpis: Vec<Kpi>,
    pub chart: String,
    pub days: Vec<DayBar>,
    pub best_day: String,
    pub sources: Vec<Row>,
    pub avg_note: String,
    pub pages: Vec<Row>,
    pub insights: Vec<Insight>,
    pub verdicts: Vec<crate::verdict::Verdict>,
    pub note: String,
    pub editable: bool,
    pub footer: String,
    pub credit: String,
    pub powered_by: bool,
    pub personal: bool,
    /// The saved segment the numbers are limited to; empty for all visitors.
    pub segment: String,
}

/// A credited source: a channel, with the referrer host when there is one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Src {
    pub channel: String,
    pub host: Option<String>,
    pub visitors: u64,
    pub revenue: f64,
    /// How many sources an "Other sites" row holds; 0 for a single source.
    pub folded: usize,
}

impl Src {
    fn per_visitor(&self) -> Option<f64> {
        (self.visitors > 0).then_some(self.revenue / self.visitors as f64)
    }

    /// "ChatGPT", "Google", "Direct traffic"
    fn name(&self) -> String {
        match &self.host {
            Some(h) => source_name(h),
            None if self.channel == "Direct" => "Direct traffic".into(),
            None => self.channel.clone(),
        }
    }

    fn label(&self) -> String {
        match (&self.host, self.folded) {
            (_, n) if n > 0 => "Other sites".into(),
            (Some(h), _) => h.clone(),
            (None, _) => self.channel.clone(),
        }
    }

    fn kind(&self) -> String {
        if self.folded > 0 {
            return format!("{} smaller referrers", self.folded);
        }
        match self.channel.as_str() {
            "AI" => "AI assistant",
            "Organic search" => "Search",
            "Direct" => "Typed or bookmarked",
            "Paid" => "Paid ad",
            "Email" => "Newsletters",
            other => other,
        }
        .into()
    }

    /// Inline logo and its email image path.
    fn icon(&self, size: u32) -> (String, String) {
        if self.folded > 0 {
            return (
                icons::glyph("globe", size, "var(--ink-2)"),
                "/assets/icons/glyph-globe.svg".into(),
            );
        }
        match &self.host {
            Some(h) => (icons::source(h, size), icons::source_src(h)),
            None => (
                icons::channel_glyph(&self.channel)
                    .map(|g| icons::glyph(g, size, "var(--ink-2)"))
                    .unwrap_or_else(|| icons::source(&self.channel, size)),
                icons::source_src(&self.channel),
            ),
        }
    }

    /// The insight card title: "ChatGPT answers", "Posts on x.com".
    fn title(&self) -> String {
        let host = self.host.clone().unwrap_or_default();
        match self.channel.as_str() {
            _ if self.host.is_none() && self.channel == "Direct" => "Direct visits".into(),
            "AI" if !host.is_empty() => format!("{} answers", self.name()),
            "Organic search" if !host.is_empty() => format!("{} search", self.name()),
            "Social" if !host.is_empty() => format!("Posts on {host}"),
            "Communities" if !host.is_empty() => format!("Threads on {}", self.name()),
            "Paid" => "Paid ads".into(),
            "Email" => "Emails".into(),
            _ if !host.is_empty() => format!("Links on {host}"),
            other => other.to_string(),
        }
    }
}

/// Sources by revenue; past `SOURCE_ROWS` the rest fold into one "Other sites" row.
pub(crate) fn sources(rows: &[BreakdownRow]) -> Vec<Src> {
    let mut out: Vec<Src> = rows
        .iter()
        .filter(|r| !r.unattributed)
        .filter_map(|r| {
            let (channel, host) = r.key.as_deref()?.split_once('|')?;
            Some(Src {
                channel: channel.to_string(),
                host: (!host.is_empty()).then(|| host.to_string()),
                visitors: r.visitors,
                revenue: r.revenue_usd,
                folded: 0,
            })
        })
        .filter(|s| s.visitors > 0 || s.revenue > 0.0)
        .collect();
    let order = |a: &Src, b: &Src| {
        b.revenue
            .total_cmp(&a.revenue)
            .then(b.visitors.cmp(&a.visitors))
            .then_with(|| a.label().cmp(&b.label()))
    };
    if out.len() > SOURCE_ROWS + 1 {
        out.sort_by(|a, b| b.visitors.cmp(&a.visitors).then(order(a, b)));
        let rest = out.split_off(SOURCE_ROWS);
        out.push(Src {
            channel: "Referral".into(),
            host: None,
            visitors: rest.iter().map(|s| s.visitors).sum(),
            revenue: rest.iter().map(|s| s.revenue).sum(),
            folded: rest.len(),
        });
    }
    out.sort_by(order);
    out
}

#[cfg(test)]
mod tests;
