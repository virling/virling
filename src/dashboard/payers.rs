//! Filter chips, customer views and source icons.

use super::*;

/// A step in a payment's path: a visit's source, or the last page before paying.
pub struct Chip {
    pub(super) icon: String,
    pub(super) label: String,
    pub(super) credited: bool,
}

/// Chips for a journey's visits in order, merging repeats and keeping at most four plus the credited one.
pub(super) fn path_chips(j: Option<&Journey>) -> Vec<Chip> {
    let mut chips: Vec<Chip> = Vec::new();
    for s in j.map(|j| j.sessions.as_slice()).unwrap_or_default() {
        match chips.last_mut() {
            Some(last) if last.label == s.source => last.credited |= s.credited,
            _ => chips.push(Chip {
                icon: icons::source(&s.source, 14),
                label: s.source.clone(),
                credited: s.credited,
            }),
        }
    }
    let mut hidden = 0;
    while chips.len() > 4 {
        let Some(i) = (1..chips.len() - 1).find(|i| !chips[*i].credited) else {
            break;
        };
        chips.remove(i);
        hidden += 1;
    }
    if hidden > 0 {
        chips.insert(
            1,
            Chip {
                icon: String::new(),
                label: format!("+{hidden}"),
                credited: false,
            },
        );
    }
    if chips.is_empty() {
        chips.push(Chip {
            icon: icons::source("Unattributed", 14),
            label: "No matched visit".into(),
            credited: false,
        });
    }
    if let Some(page) = j.and_then(|j| j.last_page.clone()) {
        chips.push(Chip {
            icon: String::new(),
            label: page,
            credited: false,
        });
    }
    chips
}

pub struct CustomerView {
    name: String,
    avatar: String,
    /// Customer, Renewal, or empty for a goal completion.
    badge: &'static str,
    /// Icon HTML and label for country, device, OS and browser.
    pub(super) chips: Vec<(String, String)>,
    icon: String,
    source: String,
    channel: String,
    spent: String,
    refunded: bool,
    status: &'static str,
    status_class: &'static str,
    provider_icon: String,
    /// From the first visit to the payment or goal.
    wait: String,
    date: String,
    /// One CSS class per day of the activity strip; the last one marks the payment or goal day.
    days: Vec<&'static str>,
    /// Journey link; empty for goal completions.
    href: String,
    /// Visitor timeline; empty when the visitor is unknown.
    visitor_href: String,
}

#[derive(Deserialize, Default)]
pub struct ReportQuery {
    pub(super) range: Option<String>,
    pub(super) from: Option<String>,
    pub(super) to: Option<String>,
    pub(super) compare: Option<String>,
    pub(super) filter: Option<String>,
    pub(super) page: Option<u32>,
    /// A goal name; payments when empty.
    pub(super) goal: Option<String>,
    /// Search over names, sources and countries.
    pub(super) q: Option<String>,
}

pub(super) fn source_of(p: &PaymentRow) -> (String, String) {
    match &p.touch {
        Some(t) => (t.source.clone(), t.channel.clone()),
        None => ("Unattributed".into(), String::new()),
    }
}

/// Stable key for the person behind a payment, so renewals and goals share one generated name.
pub(crate) fn payer_key(p: &PaymentRow) -> String {
    match (&p.customer_id, &p.visitor_id) {
        (Some(c), _) => format!("c:{}:{c}", p.provider),
        (None, Some(v)) => format!("v:{v}"),
        (None, None) => format!("p:{}:{}", p.provider, p.provider_payment_id),
    }
}

pub(super) fn encode(v: &str) -> String {
    url::form_urlencoded::byte_serialize(v.as_bytes()).collect()
}

impl CustomerView {
    pub(super) fn named(mut self, alias: Alias) -> Self {
        (self.name, self.avatar) = (alias.name, alias.avatar);
        self
    }
}

/// Builds a row's view for the site domain and its UTC offset.
pub(super) type View = Box<dyn FnOnce(&str, UtcOffset) -> CustomerView + Send>;

/// A row's name key, its search text without the name, and its view.
pub(super) type Found = (String, String, View);

/// Source, channel when it differs, and chip labels as a row shows them, lowercase; searches match within one.
pub(super) fn hay(source: &str, channel: &str, a: &Activity) -> String {
    let mut out = vec![source.to_string()];
    if channel != source {
        out.push(channel.to_string());
    }
    out.extend(chip_labels(a));
    out.join("\0").to_lowercase()
}

/// "<1m", "40m", "3h", "29d"
pub(super) fn since(d: Duration) -> String {
    match d.whole_seconds() {
        ..60 => "<1m".into(),
        60..3600 => format!("{}m", d.whole_minutes()),
        3600..86400 => format!("{}h", d.whole_hours()),
        _ => format!("{}d", d.whole_days()),
    }
}

/// Labels of `chips`, without their icons.
fn chip_labels(a: &Activity) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(c) = &a.country {
        out.push(icons::country(c));
    }
    if let Some(d) = a.device.as_deref().filter(|d| *d != "Unknown") {
        out.push(d.to_string());
    }
    for name in [&a.os, &a.browser].into_iter().flatten() {
        if name != "Other" {
            out.push(name.clone());
        }
    }
    out
}

fn chips(a: &Activity) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(c) = &a.country {
        out.push((icons::flag(c), icons::country(c)));
    }
    if let Some(d) = a.device.as_deref().filter(|d| *d != "Unknown") {
        out.push((icons::device(d), d.to_string()));
    }
    for name in [&a.os, &a.browser].into_iter().flatten() {
        if name != "Other" {
            out.push((icons::ua(name), name.clone()));
        }
    }
    out
}

/// Tint classes for sessions per day; the last day is the payment or goal day.
fn heat(days: &[u32]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = days
        .iter()
        .map(|n| match n {
            0 => "h0",
            1 => "h1",
            2 => "h2",
            _ => "h3",
        })
        .collect();
    if let Some(last) = out.last_mut() {
        *last = "pay";
    }
    out
}

pub fn payment_customer(
    p: &PaymentRow,
    a: &Activity,
    domain: &str,
    offset: UtcOffset,
) -> CustomerView {
    let (status, status_class) = status(&p.status);
    let (source, channel) = source_of(p);
    let first = p.first_touch.as_ref().map(|f| f.ts);
    CustomerView {
        name: String::new(),
        avatar: String::new(),
        badge: if p.is_renewal { "Renewal" } else { "Customer" },
        chips: chips(a),
        icon: icons::source(&source, 16),
        channel: if channel == source {
            String::new()
        } else {
            channel
        },
        source,
        spent: amount(p),
        refunded: p.status == "refunded",
        status,
        status_class,
        provider_icon: icons::provider(&p.provider, 12),
        wait: first.map(|f| since(p.ts - f)).unwrap_or_default(),
        date: local(p.ts, offset),
        days: heat(&a.days),
        href: format!(
            "{}/{}/{}",
            sites::app_path(domain, "payments"),
            p.provider,
            p.provider_payment_id
        ),
        visitor_href: p
            .visitor
            .as_deref()
            .map(|v| visitor_pages::visitor_href(domain, v))
            .unwrap_or_default(),
    }
}

/// Stable key for the person behind a goal completion, as `payer_key` keys payments.
pub(super) fn goal_key(g: &GoalRow) -> String {
    match &g.customer {
        Some(c) => format!("c:{c}"),
        None => format!("v:{}", g.visitor_id),
    }
}

pub(super) fn goal_customer(
    g: &GoalRow,
    a: &Activity,
    domain: &str,
    offset: UtcOffset,
) -> CustomerView {
    CustomerView {
        name: String::new(),
        avatar: String::new(),
        badge: if g.spent_usd > 0.0 { "Customer" } else { "" },
        chips: chips(a),
        icon: icons::source(&g.source, 16),
        channel: if g.channel == g.source {
            String::new()
        } else {
            g.channel.clone()
        },
        source: g.source.clone(),
        spent: usd(g.spent_usd),
        refunded: false,
        status: "",
        status_class: "",
        provider_icon: String::new(),
        wait: g.first_ts.map(|f| since(g.ts - f)).unwrap_or_default(),
        date: local(g.ts, offset),
        days: heat(&a.days),
        href: String::new(),
        visitor_href: visitor_pages::visitor_href(domain, &g.visitor_id),
    }
}

pub struct Summary {
    pub(super) name: &'static str,
    pub(super) value: String,
    pub(super) sub: String,
}

#[derive(Template)]
#[template(path = "payments.html")]
pub(super) struct PaymentsPage {
    pub(super) shell: Shell,
    pub(super) title: &'static str,
    pub(super) range: RangeMenu,
    pub(super) summary: Vec<Summary>,
    pub(super) path: path::PathView,
    pub(super) filters: Vec<Opt>,
    /// Payment plus each goal completed in the range.
    pub(super) goals: Vec<Opt>,
    pub(super) goal_label: String,
    pub(super) is_goal: bool,
    /// Query params the search form keeps.
    pub(super) hidden: Vec<(&'static str, String)>,
    pub(super) search: String,
    pub(super) customers: Vec<CustomerView>,
    pub(super) filter_label: &'static str,
    pub(super) prev: String,
    pub(super) next: String,
    pub(super) showing: String,
    pub(super) total: u64,
    pub(super) offset: u64,
    pub(super) never_paid: bool,
    pub(super) connected: String,
    pub(super) providers: Vec<(String, &'static str, bool)>,
}

/// The site's cached favicon; SVGs get a CSP that blocks scripts.
pub async fn icon(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let Some(site) = sites::for_account(&state.db, &account.id)
        .await
        .ok()
        .and_then(|all| all.into_iter().find(|s| s.domain == domain))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let row: Option<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT content_type, body FROM site_icons WHERE site_id = ? AND body IS NOT NULL",
    )
    .bind(&site.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((kind, body)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };
    image(kind, body, "private, max-age=86400")
}

/// The favicon of a site with a public dashboard.
pub async fn public_icon(State(state): State<AppState>, Path(domain): Path<String>) -> Response {
    let row: Option<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT i.content_type, i.body FROM site_icons i JOIN sites s ON s.id = i.site_id
         WHERE s.domain = ? AND s.public_dashboard = 1 AND i.body IS NOT NULL",
    )
    .bind(&domain)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let Some((kind, body)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };
    image(kind, body, "public, max-age=86400")
}

/// A referrer's cached favicon, served by us so no page loads images from third parties.
pub async fn source_icon(State(state): State<AppState>, Path(host): Path<String>) -> Response {
    let row = match favicon::source_host(&host) {
        Some(host) => favicon::source_body(&state.db, &host).await,
        None => None,
    };
    let Some((kind, body)) = row else {
        return StatusCode::NOT_FOUND.into_response();
    };
    image(kind, body, "public, max-age=604800")
}

fn image(kind: String, body: Vec<u8>, cache: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, kind),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox".into(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            (header::CACHE_CONTROL, cache.into()),
        ],
        body,
    )
        .into_response()
}

/// Hides the first-weeks checklist for good.
pub async fn dismiss_setup(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let ctx = match load(&state, &account, &domain, "dashboard").await {
        Ok(ctx) => ctx,
        Err(code) => return code.into_response(),
    };
    if let Err(err) = sqlx::query("UPDATE sites SET setup_dismissed = 1 WHERE id = ?")
        .bind(&ctx.site.id)
        .execute(&state.db)
        .await
    {
        tracing::error!(%err, "dismissing the checklist failed");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    Redirect::to(&sites::app_path(&ctx.site.domain, "")).into_response()
}
