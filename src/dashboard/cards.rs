//! The dashboard's tabbed cards: Channels, Pages, Location, Devices and Timing.

use std::collections::HashMap;

use time::OffsetDateTime;

use super::{FilterHref, Opt, group, link, money, usd, visit_time};
use crate::channel::source_name;
use crate::crawlers::{BotHits, by_name};
use crate::icons;
use crate::stats::{BreakdownRow, DayPoint, Dimension};
mod ai;
mod items;
mod panel;
pub use ai::*;
pub use items::*;
pub use panel::*;

/// Rows shown per card, and nested rows per opened row.
const SHOWN: usize = 5;
/// Rows loaded per tab; those past SHOWN wait behind Show all.
const LISTED: usize = 25;
const KIDS: usize = 4;
/// Below this many visitors a row's per-visitor value is marked as a small sample.
const SMALL: u64 = 40;

/// What a tab lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Channel,
    Source,
    Campaign,
    Keyword,
    Landing,
    Before,
    Money,
    Country,
    City,
    Language,
    Device,
    Browser,
    Os,
    Weekday,
    Hour,
}

impl Tab {
    /// The breakdown of the rows; None reads the pages viewed last before paying.
    pub fn dimension(self) -> Option<Dimension> {
        Some(match self {
            Tab::Channel => Dimension::Channel,
            Tab::Source => Dimension::ChannelSource,
            Tab::Campaign => Dimension::Campaign,
            Tab::Keyword => Dimension::Keyword,
            Tab::Landing => Dimension::LandingPage,
            Tab::Before | Tab::Money => return None,
            Tab::Country => Dimension::Country,
            Tab::City => Dimension::CountryCity,
            Tab::Language => Dimension::Language,
            Tab::Device => Dimension::Device,
            Tab::Browser => Dimension::Browser,
            Tab::Os => Dimension::Os,
            Tab::Weekday => Dimension::Weekday,
            Tab::Hour => Dimension::WeekdayHour,
        })
    }

    /// The breakdown nested under each row, keyed "row|...".
    pub fn kids(self) -> Option<Dimension> {
        match self {
            Tab::Channel => Some(Dimension::ChannelSource),
            Tab::Landing => Some(Dimension::PageSource),
            Tab::Country => Some(Dimension::CountryCity),
            Tab::Device => Some(Dimension::DeviceOs),
            _ => None,
        }
    }

    /// Header of the first column.
    fn head(self) -> &'static str {
        match self {
            Tab::Channel => "Channel",
            Tab::Source => "Source",
            Tab::Campaign => "Campaign or tracked link",
            Tab::Keyword => "Search term",
            Tab::Landing => "First page of the visit",
            Tab::Before => "Last page before checkout",
            Tab::Money => "Page read before paying",
            Tab::Country => "Country",
            Tab::City => "City",
            Tab::Language => "Browser language",
            Tab::Device => "Device",
            Tab::Browser => "Browser",
            Tab::Os => "Operating system",
            Tab::Weekday => "Weekday",
            Tab::Hour => "Hour",
        }
    }

    fn foot(self) -> &'static str {
        match self {
            Tab::Channel => {
                "Click a channel to filter. A visitor who came from two channels counts in both."
            }
            Tab::Source => "Click a source to filter.",
            Tab::Campaign => "Tracked links and utm_campaign tags.",
            Tab::Keyword => "From utm_term on your links.",
            Tab::Landing => "Click a page to filter. Open it to see where its visitors came from.",
            Tab::Before => "Visitors here means everyone who viewed the page.",
            Tab::Money => {
                "Revenue of buyers who viewed the page before paying. Pages with no revenue come last."
            }
            Tab::Country => "Click a country to filter. Open it to see its cities.",
            Tab::City => "Located from IP, approximate.",
            Tab::Language => "Click a language to filter. From the browser setting.",
            Tab::Device => "Open a device to see its systems.",
            Tab::Browser | Tab::Os => "From the user agent.",
            Tab::Weekday | Tab::Hour => "When visits began, in your site's time zone.",
        }
    }
}

pub struct Spec {
    /// Query param for the tab, also the card's anchor.
    pub key: &'static str,
    title: &'static str,
    label: &'static str,
    pub(super) tabs: &'static [(&'static str, &'static str, Tab)],
    empty: (&'static str, &'static str),
}

pub const SPECS: [Spec; 5] = [
    Spec {
        key: "channels",
        title: "Channels",
        label: "Break channels down by",
        tabs: &[
            ("channel", "Channel", Tab::Channel),
            ("source", "Source", Tab::Source),
            ("campaign", "Campaign", Tab::Campaign),
            ("keyword", "Keyword", Tab::Keyword),
        ],
        empty: (
            "No visits yet",
            "Channels, sources and campaigns show up after the first visit.",
        ),
    },
    Spec {
        key: "pages",
        title: "Pages",
        label: "Break pages down by",
        tabs: &[
            ("landing", "Landing page", Tab::Landing),
            ("before", "Before paying", Tab::Before),
            ("money", "Money pages", Tab::Money),
        ],
        empty: (
            "No pages yet",
            "You will see which pages people land on and which ones sell.",
        ),
    },
    Spec {
        key: "location",
        title: "Location",
        label: "Break location down by",
        tabs: &[
            ("country", "Country", Tab::Country),
            ("city", "City", Tab::City),
            ("language", "Language", Tab::Language),
        ],
        empty: (
            "No locations yet",
            "Countries and cities show up after the first visit.",
        ),
    },
    Spec {
        key: "devices",
        title: "Devices",
        label: "Break devices down by",
        tabs: &[
            ("device", "Device", Tab::Device),
            ("browser", "Browser", Tab::Browser),
            ("os", "OS", Tab::Os),
        ],
        empty: (
            "No devices yet",
            "Devices, browsers and systems show up after the first visit.",
        ),
    },
    Spec {
        key: "timing",
        title: "Timing",
        label: "Break timing down by",
        tabs: &[
            ("weekday", "Weekday", Tab::Weekday),
            ("hour", "Hour", Tab::Hour),
        ],
        empty: (
            "No visits yet",
            "You will see which days and hours bring visitors and sales.",
        ),
    },
];

/// The tab one card shows, read from the query string.
pub struct Pick {
    spec: &'static Spec,
    tab: usize,
}

pub fn picks(q: &HashMap<String, String>) -> Vec<Pick> {
    SPECS
        .iter()
        .map(|spec| Pick {
            spec,
            tab: q
                .get(spec.key)
                .and_then(|t| spec.tabs.iter().position(|(k, _, _)| k == t))
                .unwrap_or(0),
        })
        .collect()
}

/// The non-default tab params of `picks`, for links that keep the other cards as they are.
pub fn params(picks: &[Pick]) -> Vec<(&'static str, &'static str)> {
    picks
        .iter()
        .filter(|p| p.tab != 0)
        .map(|p| (p.spec.key, p.spec.tabs[p.tab].0))
        .collect()
}

pub struct BarRow {
    pub(super) id: String,
    pub(super) icon: String,
    pub(super) name: String,
    pub(super) sub: String,
    pub(super) mono: bool,
    pub(super) kid: bool,
    pub(super) visitors: String,
    pub(super) revenue: String,
    pub(super) per_visitor: String,
    /// Average visit time, empty on rows under a channel.
    pub(super) visit: String,
    /// Share of payments refunded; empty when the table has no such column.
    pub(super) refund: String,
    pub(super) small: bool,
    /// Revenue in range from a visit before it, so no visitors to show.
    pub(super) earlier: bool,
    /// Per visitor against the site average, "1.4x"; empty without an average.
    pub(super) ratio: String,
    pub(super) tone: &'static str,
    /// Filters the dashboard to this row; empty when it cannot.
    pub(super) href: String,
    pub(super) kids: Vec<BarRow>,
    /// A tracked link's short URL, with a copy button.
    pub(super) copy: String,
    /// Past the first SHOWN rows, so hidden until Show all.
    pub(super) more: bool,
    /// Logos of the top sources inside the row, and how many other sources it has.
    pub(super) logos: Vec<String>,
    pub(super) others: usize,
    /// Revenue against the panel's top row, in percent, for the bar under it.
    pub(super) share: f64,
}

/// One tab's rows; every tab is rendered so switching needs no reload.
pub struct Panel {
    pub(super) on: bool,
    /// Shows the average visit time column.
    pub(super) timed: bool,
    pub(super) head: &'static str,
    pub(super) rows: Vec<BarRow>,
    /// Shows the refunded column.
    pub(super) refunds: bool,
    /// Some row has revenue; without any, the revenue columns are hidden.
    pub(super) revenue: bool,
    pub(super) openable: bool,
    pub(super) foot: String,
    /// Where the "Tracked link" form posts; empty on tabs without one.
    pub(super) new_link: String,
    /// The share card page for this range; empty off the Channel tab and on public dashboards.
    pub(super) share: String,
    /// Feedback on a tracked link just made, shown in the footer.
    pub(super) note: String,
    /// Title and text shown when the panel has no rows.
    pub(super) empty: (&'static str, &'static str),
    /// Draws the Hour tab's grid in place of rows.
    pub(super) grid: Option<Heat>,
}

pub struct TabCard {
    pub(super) key: &'static str,
    pub(super) title: &'static str,
    pub(super) label: &'static str,
    pub(super) tabs: Vec<Opt>,
    pub(super) panels: Vec<Panel>,
}

impl TabCard {
    pub(super) fn openable(&self) -> bool {
        self.panels.iter().any(|p| p.openable)
    }

    /// The share card page, from the panel that has one.
    pub(super) fn share(&self) -> &str {
        self.panels
            .iter()
            .map(|p| p.share.as_str())
            .find(|s| !s.is_empty())
            .unwrap_or("")
    }

    /// Where the tracked link form posts, from the panel that has one.
    pub(super) fn new_link(&self) -> &str {
        self.panels
            .iter()
            .map(|p| p.new_link.as_str())
            .find(|s| !s.is_empty())
            .unwrap_or("")
    }
}

/// "up" at 1.15x the average or more, "down" at 0.85x or less.
pub fn tone(x: f64) -> &'static str {
    if x >= 1.15 {
        "up"
    } else if x <= 0.85 {
        "down"
    } else {
        "flat"
    }
}

/// Site-wide numbers every row is measured against.
pub struct Base {
    pub visitors: u64,
    pub revenue: f64,
    /// Revenue per visitor; None until a payment matched.
    pub avg: Option<f64>,
    /// Rows under `SMALL` visitors get a small-sample note.
    pub warn_small: bool,
    /// Shows revenue as a share and per visitor as a ratio, for the public page.
    pub hide: bool,
}

/// One row before formatting: what it shows and which filter params it sets.
struct Item {
    icon: String,
    name: String,
    sub: String,
    mono: bool,
    filter: Vec<(&'static str, String)>,
    row: BreakdownRow,
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// "English (US)", "German" or "pt-BR" for a tag like "en-US"; unknown languages keep their tag.
pub fn language_name(tag: &str) -> String {
    let (lang, region) = tag.split_once('-').unwrap_or((tag, ""));
    let Some(name) = LANGUAGES.iter().find(|l| l.0 == lang).map(|l| l.1) else {
        return tag.to_string();
    };
    match region {
        "" => name.to_string(),
        "US" => format!("{name} (US)"),
        "GB" => format!("{name} (UK)"),
        r => format!("{name} ({})", icons::country(r)),
    }
}

/// The region's flag, else a language glyph.
pub fn language_icon(tag: &str) -> String {
    tag.split_once('-')
        .map(|(_, region)| icons::flag(region))
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| icons::glyph("language", 16, "var(--ink-2)"))
}

/// ISO 639-1 codes of common browser languages and their English names.
const LANGUAGES: &[(&str, &str)] = &[
    ("ar", "Arabic"),
    ("bg", "Bulgarian"),
    ("bn", "Bengali"),
    ("ca", "Catalan"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fil", "Filipino"),
    ("fr", "French"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("ms", "Malay"),
    ("nb", "Norwegian"),
    ("nl", "Dutch"),
    ("no", "Norwegian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sr", "Serbian"),
    ("sv", "Swedish"),
    ("ta", "Tamil"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("vi", "Vietnamese"),
    ("zh", "Chinese"),
];

#[cfg(test)]
mod tests;
