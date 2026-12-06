use axum::Json;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use time::{Date, Duration, OffsetDateTime};

use crate::app::AppState;
use crate::auth::{hash_token, random_token};
use crate::dashboard::{RANGES, blocking, resolve_range};
use crate::retention::Retention;
use crate::sites::{self, Site};
use crate::stats::{BreakdownRow, Dimension, PaymentFilter, PaymentRow, Period, Totals};
use crate::visitors::Timeline;

pub const KEY_PREFIX: &str = "vk_";
const MAX_DAYS: i64 = 3660;
pub const MAX_PAYMENTS: u32 = 200;
pub const MAX_ROWS: usize = 1000;

/// Breakdown dimensions by API name, with what each row is.
pub const DIMENSIONS: [(&str, Dimension, &str); 11] = [
    (
        "channel",
        Dimension::Channel,
        "Channel of the visit, such as Search, Communities, Social, AI, Email, Paid, Referral or Direct",
    ),
    (
        "referrer",
        Dimension::Referrer,
        "Referring domain of the visit",
    ),
    ("campaign", Dimension::Campaign, "utm_campaign of the visit"),
    ("keyword", Dimension::Keyword, "utm_term of the visit"),
    (
        "landing_page",
        Dimension::LandingPage,
        "First page of the visit",
    ),
    (
        "page",
        Dimension::Page,
        "Every page viewed; a payment counts for each page of its credited visit",
    ),
    ("country", Dimension::Country, "Two-letter country code"),
    (
        "device",
        Dimension::Device,
        "Desktop, Mobile, Tablet or Unknown",
    ),
    ("browser", Dimension::Browser, "Browser name"),
    ("os", Dimension::Os, "Operating system"),
    (
        "language",
        Dimension::Language,
        "Browser language, such as en or en-US",
    ),
];

pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    fn new(code: StatusCode, msg: impl Into<String>) -> Self {
        ApiError(code, msg.into())
    }

    fn bad(msg: impl Into<String>) -> Self {
        ApiError::new(StatusCode::BAD_REQUEST, msg)
    }
}

impl From<StatusCode> for ApiError {
    fn from(code: StatusCode) -> Self {
        ApiError(code, "try again".into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// The account of a valid, unrevoked API key.
pub async fn key_account(db: &SqlitePool, key: &str) -> Option<String> {
    let row: Option<(String, String, Option<i64>)> = sqlx::query_as(
        "SELECT k.id, k.account_id, k.last_used_at FROM api_keys k JOIN accounts a ON a.id = k.account_id WHERE k.key_hash = ? AND k.revoked_at IS NULL AND a.suspended_at IS NULL",
    )
    .bind(hash_token(key))
    .fetch_optional(db)
    .await
    .ok()
    .flatten();
    let (id, account, used) = row?;
    if used.is_none_or(|t| t < now() - 60) {
        let _ = sqlx::query("UPDATE api_keys SET last_used_at = ? WHERE id = ?")
            .bind(now())
            .bind(&id)
            .execute(db)
            .await;
    }
    Some(account)
}

/// The key from an `Authorization: Bearer` header.
pub fn bearer(parts: &Parts) -> Option<&str> {
    let value = parts.headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, key) = value.trim().split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| key.trim())
}

/// The account behind the request's API key; 401 without a valid one.
pub struct KeyAccount {
    pub id: String,
}

impl FromRequestParts<AppState> for KeyAccount {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let unauthorized = || {
            ApiError::new(
                StatusCode::UNAUTHORIZED,
                "missing or invalid API key; send Authorization: Bearer <key>",
            )
        };
        let key = bearer(parts).ok_or_else(unauthorized)?;
        let id = key_account(&state.db, key).await.ok_or_else(unauthorized)?;
        Ok(KeyAccount { id })
    }
}

#[derive(Debug, sqlx::FromRow)]
pub struct KeyRow {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

/// Stores a new key and returns it; only its hash is kept.
pub async fn create_key(db: &SqlitePool, account_id: &str, name: &str) -> anyhow::Result<String> {
    let key = format!("{KEY_PREFIX}{}", random_token());
    let name: String = name.trim().chars().take(60).collect();
    sqlx::query(
        "INSERT INTO api_keys (id, account_id, name, key_hash, prefix, created_at) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(account_id)
    .bind(if name.is_empty() { "API key" } else { &name })
    .bind(hash_token(&key))
    .bind(&key[..KEY_PREFIX.len() + 8])
    .bind(now())
    .execute(db)
    .await?;
    Ok(key)
}

pub async fn list_keys(db: &SqlitePool, account_id: &str) -> sqlx::Result<Vec<KeyRow>> {
    sqlx::query_as(
        "SELECT id, name, prefix, created_at, last_used_at FROM api_keys
         WHERE account_id = ? AND revoked_at IS NULL ORDER BY created_at, id",
    )
    .bind(account_id)
    .fetch_all(db)
    .await
}

pub async fn revoke_key(db: &SqlitePool, account_id: &str, id: &str) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE api_keys SET revoked_at = ? WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
    )
    .bind(now())
    .bind(id)
    .bind(account_id)
    .execute(db)
    .await?;
    Ok(())
}

/// A date range: a preset like the dashboard's, or explicit local dates.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RangeQuery {
    /// today, 7d, 30d, 90d, 12m or all
    pub range: Option<String>,
    /// YYYY-MM-DD, with `to`
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RangeOut {
    pub from: String,
    pub to: String,
    pub timezone: String,
}

impl RangeOut {
    fn of(p: &Period) -> Self {
        RangeOut {
            from: p.from.to_string(),
            to: p.to.to_string(),
            timezone: p.tz.clone(),
        }
    }
}

fn parse_date(s: &str) -> Result<Date, ApiError> {
    crate::dashboard::daterange::parse_day(s)
        .ok_or_else(|| ApiError::bad(format!("{s:?} is not a date like 2026-09-30")))
}

/// The account's site with this domain; 404 for any other.
async fn site(state: &AppState, account: &str, domain: &str) -> Result<Site, ApiError> {
    let all = sites::for_account(&state.db, account)
        .await
        .map_err(|_| ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;
    let domain = sites::normalize_domain(domain).unwrap_or_default();
    all.into_iter()
        .find(|s| s.domain == domain)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "site not found"))
}

/// The site and the local-date period a query asks for.
async fn site_period(
    state: &AppState,
    account: &str,
    domain: &str,
    q: &RangeQuery,
) -> Result<(Site, Period), ApiError> {
    let site = site(state, account, domain).await?;
    let explicit = match (q.from.as_deref(), q.to.as_deref()) {
        (Some(f), Some(t)) => Some((parse_date(f)?, parse_date(t)?)),
        (None, None) => None,
        _ => return Err(ApiError::bad("from and to go together")),
    };
    if let Some(key) = q.range.as_deref()
        && !RANGES.iter().any(|r| r.0 == key)
    {
        return Err(ApiError::bad(
            "range must be one of today, 7d, 30d, 90d, 12m, all",
        ));
    }
    if let Some((from, to)) = explicit {
        if from > to || (to - from).whole_days() >= MAX_DAYS {
            return Err(ApiError::bad(
                "from must not be after to, and the range must be under 10 years",
            ));
        }
        let tz = site.timezone.clone();
        return Ok((site, Period { from, to, tz }));
    }
    let store = state.events.clone();
    let (id, tz) = (site.id.clone(), site.timezone.clone());
    let (today, first_day) = blocking(move || {
        let offset = store.utc_offset(&tz)?;
        Ok((
            OffsetDateTime::now_utc().to_offset(offset).date(),
            store.first_event(&id)?.map(|t| t.to_offset(offset).date()),
        ))
    })
    .await?;
    let (_, _, days, _) = resolve_range(today, first_day, q.range.as_deref());
    let period = Period {
        from: today - Duration::days(days - 1),
        to: today,
        tz: site.timezone.clone(),
    };
    Ok((site, period))
}

#[derive(Debug, Serialize)]
pub struct SiteOut {
    pub domain: String,
    pub timezone: String,
}

pub async fn sites_for(state: &AppState, account: &str) -> Result<Vec<SiteOut>, ApiError> {
    let all = sites::for_account(&state.db, account)
        .await
        .map_err(|_| ApiError::from(StatusCode::SERVICE_UNAVAILABLE))?;
    Ok(all
        .into_iter()
        .map(|s| SiteOut {
            domain: s.domain,
            timezone: s.timezone,
        })
        .collect())
}

/// Relative change from the previous period, e.g. 0.25 for +25%; None when there is nothing to compare.
#[derive(Debug, Serialize)]
pub struct Change {
    pub visitors: Option<f64>,
    pub revenue_usd: Option<f64>,
    pub payments: Option<f64>,
    pub conversion: Option<f64>,
    pub revenue_per_visitor: Option<f64>,
}

fn change(cur: Option<f64>, prev: Option<f64>) -> Option<f64> {
    match (cur, prev) {
        (Some(c), Some(p)) if p != 0.0 => Some((c - p) / p),
        _ => None,
    }
}

#[derive(Debug, Serialize)]
pub struct OverviewOut {
    pub site: String,
    pub range: RangeOut,
    pub previous_range: RangeOut,
    pub current: Totals,
    pub previous: Totals,
    pub change: Change,
}

pub async fn overview_for(
    state: &AppState,
    account: &str,
    domain: &str,
    q: &RangeQuery,
) -> Result<OverviewOut, ApiError> {
    let (site, period) = site_period(state, account, domain, q).await?;
    let store = state.events.clone();
    let (id, p) = (site.id.clone(), period.clone());
    let o = blocking(move || store.overview(&id, &p)).await?;
    let (c, p) = (&o.current, &o.previous);
    let change = Change {
        visitors: change(Some(c.visitors as f64), Some(p.visitors as f64)),
        revenue_usd: change(Some(c.revenue_usd), Some(p.revenue_usd)),
        payments: change(Some(c.payments as f64), Some(p.payments as f64)),
        conversion: change(c.conversion, p.conversion),
        revenue_per_visitor: change(c.revenue_per_visitor, p.revenue_per_visitor),
    };
    Ok(OverviewOut {
        site: site.domain,
        range: RangeOut::of(&period),
        previous_range: RangeOut::of(&period.previous()),
        current: o.current,
        previous: o.previous,
        change,
    })
}

#[derive(Debug, Deserialize, Default)]
pub struct BreakdownQuery {
    pub range: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct BreakdownOut {
    pub site: String,
    pub range: RangeOut,
    pub dimension: String,
    /// Rows before `limit` was applied.
    pub total: usize,
    /// Most revenue first, then most visitors.
    pub rows: Vec<BreakdownRow>,
}

pub async fn breakdown_for(
    state: &AppState,
    account: &str,
    domain: &str,
    dimension: &str,
    q: &BreakdownQuery,
) -> Result<BreakdownOut, ApiError> {
    let Some((name, dim, _)) = DIMENSIONS.iter().find(|d| d.0 == dimension) else {
        let names: Vec<&str> = DIMENSIONS.iter().map(|d| d.0).collect();
        return Err(ApiError::bad(format!(
            "dimension must be one of {}",
            names.join(", ")
        )));
    };
    let range = RangeQuery {
        range: q.range.clone(),
        from: q.from.clone(),
        to: q.to.clone(),
    };
    let (site, period) = site_period(state, account, domain, &range).await?;
    let store = state.events.clone();
    let (id, p, d) = (site.id.clone(), period.clone(), *dim);
    let mut rows = blocking(move || store.breakdown(&id, &p, d)).await?;
    let total = rows.len();
    rows.truncate(q.limit.unwrap_or(100).clamp(1, MAX_ROWS));
    Ok(BreakdownOut {
        site: site.domain,
        range: RangeOut::of(&period),
        dimension: name.to_string(),
        total,
        rows,
    })
}

#[derive(Debug, Deserialize, Default)]
pub struct PaymentsQuery {
    pub range: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    /// all, attributed, unattributed or refunded
    pub filter: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct PaymentsOut {
    pub site: String,
    pub range: RangeOut,
    pub filter: String,
    pub total: u64,
    pub limit: u32,
    pub offset: u32,
    /// Newest first.
    pub rows: Vec<PaymentRow>,
}

pub async fn payments_for(
    state: &AppState,
    account: &str,
    domain: &str,
    q: &PaymentsQuery,
) -> Result<PaymentsOut, ApiError> {
    let name = q.filter.as_deref().unwrap_or("all");
    let filter = PaymentFilter::parse(name).ok_or_else(|| {
        ApiError::bad("filter must be one of all, attributed, unattributed, refunded")
    })?;
    let range = RangeQuery {
        range: q.range.clone(),
        from: q.from.clone(),
        to: q.to.clone(),
    };
    let (site, period) = site_period(state, account, domain, &range).await?;
    let (limit, offset) = (
        q.limit.unwrap_or(20).clamp(1, MAX_PAYMENTS),
        q.offset.unwrap_or(0),
    );
    let store = state.events.clone();
    let (id, p) = (site.id.clone(), period.clone());
    let page = blocking(move || store.payment_list(&id, &p, filter, limit, offset)).await?;
    Ok(PaymentsOut {
        site: site.domain,
        range: RangeOut::of(&period),
        filter: name.to_string(),
        total: page.total,
        limit,
        offset,
        rows: page.rows,
    })
}

#[derive(Debug, Serialize)]
pub struct RetentionOut {
    pub site: String,
    /// Customers whose first payment falls in this range.
    pub range: RangeOut,
    #[serde(flatten)]
    pub retention: Retention,
}

#[derive(Debug, Serialize)]
pub struct VerdictsOut {
    pub site: String,
    pub range: RangeOut,
    pub previous_range: RangeOut,
    pub verdicts: Vec<crate::verdict::Verdict>,
}

/// One rule-based line per channel against the period before.
pub async fn verdicts_for(
    state: &AppState,
    account: &str,
    domain: &str,
    q: &RangeQuery,
) -> Result<VerdictsOut, ApiError> {
    let (site, period) = site_period(state, account, domain, q).await?;
    let store = state.events.clone();
    let (id, p) = (site.id.clone(), period.clone());
    let (cur, prev) = blocking(move || {
        Ok((
            store.breakdown(&id, &p, Dimension::Channel)?,
            store.breakdown(&id, &p.previous(), Dimension::Channel)?,
        ))
    })
    .await?;
    Ok(VerdictsOut {
        site: site.domain,
        range: RangeOut::of(&period),
        previous_range: RangeOut::of(&period.previous()),
        verdicts: crate::verdict::verdicts(&cur, &prev),
    })
}

pub async fn retention_for(
    state: &AppState,
    account: &str,
    domain: &str,
    q: &RangeQuery,
) -> Result<RetentionOut, ApiError> {
    let (site, period) = site_period(state, account, domain, q).await?;
    let store = state.events.clone();
    let (id, p) = (site.id.clone(), period.clone());
    let retention = blocking(move || store.retention(&id, &p, OffsetDateTime::now_utc())).await?;
    Ok(RetentionOut {
        site: site.domain,
        range: RangeOut::of(&period),
        retention,
    })
}

#[derive(Debug, Serialize)]
pub struct VisitorOut {
    pub site: String,
    #[serde(flatten)]
    pub timeline: Timeline,
}

pub async fn visitor_for(
    state: &AppState,
    account: &str,
    domain: &str,
    visitor_id: &str,
) -> Result<VisitorOut, ApiError> {
    let site = site(state, account, domain).await?;
    let store = state.events.clone();
    let (id, visitor) = (site.id.clone(), visitor_id.to_string());
    let timeline = blocking(move || store.timeline(&id, &visitor))
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "visitor not found"))?;
    Ok(VisitorOut {
        site: site.domain,
        timeline,
    })
}

#[derive(Debug, Serialize)]
pub struct AiAnswersOut {
    pub site: String,
    pub range: RangeOut,
    /// The range `previous` counts are from.
    pub previous_range: RangeOut,
    pub assistants: Vec<crate::dashboard::answers::AssistantOut>,
}

pub async fn ai_answers_for(
    state: &AppState,
    account: &str,
    domain: &str,
    q: &RangeQuery,
) -> Result<AiAnswersOut, ApiError> {
    let (site, period) = site_period(state, account, domain, q).await?;
    let assistants = crate::dashboard::answers::report(state, &site.id, &period).await?;
    Ok(AiAnswersOut {
        site: site.domain,
        range: RangeOut::of(&period),
        previous_range: RangeOut::of(&period.previous()),
        assistants,
    })
}

#[derive(Debug, Serialize)]
pub struct SitesOut {
    pub sites: Vec<SiteOut>,
}

pub async fn sites(State(state): State<AppState>, key: KeyAccount) -> ApiResult<SitesOut> {
    Ok(Json(SitesOut {
        sites: sites_for(&state, &key.id).await?,
    }))
}

pub async fn overview(
    State(state): State<AppState>,
    key: KeyAccount,
    Path(domain): Path<String>,
    Query(q): Query<RangeQuery>,
) -> ApiResult<OverviewOut> {
    Ok(Json(overview_for(&state, &key.id, &domain, &q).await?))
}

pub async fn breakdown(
    State(state): State<AppState>,
    key: KeyAccount,
    Path((domain, dimension)): Path<(String, String)>,
    Query(q): Query<BreakdownQuery>,
) -> ApiResult<BreakdownOut> {
    Ok(Json(
        breakdown_for(&state, &key.id, &domain, &dimension, &q).await?,
    ))
}

pub async fn payments(
    State(state): State<AppState>,
    key: KeyAccount,
    Path(domain): Path<String>,
    Query(q): Query<PaymentsQuery>,
) -> ApiResult<PaymentsOut> {
    Ok(Json(payments_for(&state, &key.id, &domain, &q).await?))
}

pub async fn retention(
    State(state): State<AppState>,
    key: KeyAccount,
    Path(domain): Path<String>,
    Query(q): Query<RangeQuery>,
) -> ApiResult<RetentionOut> {
    Ok(Json(retention_for(&state, &key.id, &domain, &q).await?))
}

pub async fn ai_answers(
    State(state): State<AppState>,
    key: KeyAccount,
    Path(domain): Path<String>,
    Query(q): Query<RangeQuery>,
) -> ApiResult<AiAnswersOut> {
    Ok(Json(ai_answers_for(&state, &key.id, &domain, &q).await?))
}

pub async fn visitor(
    State(state): State<AppState>,
    key: KeyAccount,
    Path((domain, visitor_id)): Path<(String, String)>,
) -> ApiResult<VisitorOut> {
    Ok(Json(
        visitor_for(&state, &key.id, &domain, &visitor_id).await?,
    ))
}

#[derive(Debug, Serialize)]
pub struct AnnotationOut {
    pub id: i64,
}

/// Marks a launch, post, deploy or price change on the revenue chart.
pub async fn annotate(
    State(state): State<AppState>,
    key: KeyAccount,
    Path(domain): Path<String>,
    Json(input): Json<crate::launches::LaunchInput>,
) -> ApiResult<AnnotationOut> {
    let site = site(&state, &key.id, &domain).await?;
    let id = crate::launches::add(&state.db, &site.id, &input)
        .await
        .map_err(|(code, msg)| ApiError::new(code, msg))?;
    Ok(Json(AnnotationOut { id }))
}

#[cfg(test)]
pub(crate) mod tests;
