//! The revenue and payment provider steps of setup, and the checkout step.

use super::*;

pub struct ProviderCard {
    key: &'static str,
    name: &'static str,
    key_label: &'static str,
    placeholder: &'static str,
    help: &'static str,
    help_url: &'static str,
    note: &'static str,
    selected: bool,
    /// The connection also asks for the store's address.
    store: bool,
}

fn provider_card(p: Provider, selected: bool) -> ProviderCard {
    let (name, key_label, placeholder, help, help_url, note) = match p {
        Provider::Stripe => (
            "Stripe",
            "Restricted key",
            "rk_live_...",
            "How to create a read-only key, 1 minute",
            "https://docs.stripe.com/keys/restricted-api-keys",
            "Create a restricted key with Read access to Charges, Checkout Sessions, Customers, Events, Invoices, Subscriptions and PaymentIntents. Leave everything else at None. Secret keys (sk_) are refused.",
        ),
        Provider::Dodo => (
            "Dodo Payments",
            "API key",
            "Dodo Payments API key",
            "How to create a read-only key, 1 minute",
            "https://docs.dodopayments.com/api-reference/introduction",
            "Virling only reads payments, refunds and subscriptions with this key. Live and test mode keys both work.",
        ),
        Provider::Polar => (
            "Polar",
            "Organization token",
            "polar_oat_...",
            "How to create a read-only key, 1 minute",
            "https://docs.polar.sh/integrate/oat",
            "Create an organization access token with the orders:read and refunds:read scopes, plus subscriptions:read so retention knows who still pays. No other scopes are needed.",
        ),
        Provider::LemonSqueezy => (
            "LemonSqueezy",
            "API key",
            "eyJ0eXAiOiJKV1QiLCJhbGciOi...",
            "How to create an API key, 1 minute",
            "https://docs.lemonsqueezy.com/guides/developer-guide/getting-started",
            "LemonSqueezy API keys cannot be made read-only and cover every store on your account. Virling reads orders and subscription invoices, adds a webhook to each store so payments link to visits, and stores the key encrypted. Delete it in LemonSqueezy at any time to revoke access.",
        ),
        Provider::Creem => (
            "Creem",
            "API key",
            "creem_...",
            "How to create a scoped key, 1 minute",
            "https://docs.creem.io/api-reference/introduction",
            "Create an API key with the transactions:read and subscriptions:read scopes, plus webhooks:write so Virling can add one webhook that links checkouts to visits. Live and test mode keys both work.",
        ),
        Provider::WooCommerce => (
            "WooCommerce",
            "Consumer key and secret",
            "ck_...:cs_...",
            "How to create a read-only key, 1 minute",
            "https://woocommerce.com/document/woocommerce-rest-api/",
            "Create a REST API key with Read permission, then paste the consumer key and secret joined by a colon. Virling reads orders, refunds and, with WooCommerce Subscriptions, subscriptions.",
        ),
        Provider::Shopify => (
            "Shopify",
            "Admin API access token",
            "shpat_...",
            "How to create a read-only token, 2 minutes",
            "https://help.shopify.com/en/manual/apps/app-types/custom-apps",
            "Create a custom app in your Shopify admin with only the read_orders scope, install it, and paste its Admin API access token with your store's myshopify.com address.",
        ),
        Provider::RevenueCat => (
            "RevenueCat",
            "V2 secret key",
            "sk_...",
            "How to create a V2 key, 1 minute",
            "https://www.revenuecat.com/docs/projects/authentication",
            "Create a V2 secret API key with read access to Project configuration and Customer information, plus read and write access to Integrations so Virling can add one webhook. Purchases, renewals and refunds arrive by that webhook.",
        ),
        Provider::Paddle => (
            "Paddle",
            "API key",
            "pdl_live_apikey_...",
            "How to create a read-only key, 1 minute",
            "https://developer.paddle.com/api-reference/about/api-keys",
            "Create an API key with the transaction.read and adjustment.read permissions, plus subscription.read so retention knows who still pays. No other permissions are needed. Live and sandbox keys both work.",
        ),
    };
    ProviderCard {
        key: p.as_str(),
        name,
        key_label,
        placeholder,
        help,
        help_url,
        note,
        selected,
        store: p.needs_store(),
    }
}

pub struct ConnectedRow {
    key: &'static str,
    name: &'static str,
    hint: String,
    synced: String,
    error: String,
}

pub struct ConnectedStats {
    rows: Vec<ConnectedRow>,
    payments: String,
    revenue: String,
    zero: bool,
    attributed: u64,
    syncing: bool,
}

#[derive(Template)]
#[template(path = "setup_payments.html")]
struct PaymentsStep {
    step: u8,
    done: Done,
    domain: String,
    cards: Vec<ProviderCard>,
    error: Option<String>,
    connected: Option<ConnectedStats>,
    replacing: bool,
}

#[derive(Deserialize)]
pub struct ProviderQuery {
    pub(super) provider: Option<String>,
    replace: Option<String>,
}

type ConnectedDbRow = (String, Option<i64>, Option<String>, Vec<u8>, Vec<u8>);

/// The last four characters of a key, never more.
pub(crate) fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.len() < 8 {
        return String::new();
    }
    chars[chars.len() - 4..].iter().collect()
}

/// Shows a key form for every provider not yet connected, plus the one whose key is being replaced.
fn payments_page(
    site: Site,
    connected: Option<ConnectedStats>,
    want: Option<Provider>,
    replace: Option<Provider>,
    error: Option<String>,
) -> PaymentsStep {
    let linked: Vec<&str> = connected
        .as_ref()
        .map(|c| c.rows.iter().map(|r| r.key).collect())
        .unwrap_or_default();
    let replace = replace.filter(|p| linked.contains(&p.as_str()));
    let open: Vec<Provider> = Provider::ALL
        .into_iter()
        .filter(|p| Some(*p) == replace || !linked.contains(&p.as_str()))
        .collect();
    let selected = replace
        .or(want.filter(|p| open.contains(p)))
        .or(open.first().copied());
    PaymentsStep {
        step: 3,
        done: Done::default(),
        domain: site.domain,
        cards: open
            .into_iter()
            .map(|p| provider_card(p, selected == Some(p)))
            .collect(),
        error,
        connected,
        replacing: replace.is_some(),
    }
}

async fn connected_stats(
    state: &AppState,
    site: &Site,
) -> Result<Option<ConnectedStats>, StatusCode> {
    let rows: Vec<ConnectedDbRow> = sqlx::query_as(
        "SELECT provider, last_synced_at, last_error, key_ciphertext, key_nonce FROM integrations
         WHERE site_id = ? ORDER BY created_at",
    )
    .bind(&site.id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if rows.is_empty() {
        return Ok(None);
    }
    let store = state.events.clone();
    let (id, tz) = (site.id.clone(), site.timezone.clone());
    let (totals, attributed) = blocking(move || {
        let today = time::OffsetDateTime::now_utc()
            .to_offset(store.utc_offset(&tz)?)
            .date();
        let period = Period {
            from: today - time::Duration::days(89),
            to: today,
            tz,
        };
        Ok((
            store.overview(&id, &period)?.current,
            store
                .payment_list(&id, &period, PaymentFilter::Attributed, 0, 0)?
                .total,
        ))
    })
    .await?;
    let now = time::OffsetDateTime::now_utc();
    Ok(Some(ConnectedStats {
        syncing: rows.iter().any(|r| r.1.is_none()),
        rows: rows
            .into_iter()
            .filter_map(|(provider, synced, error, ciphertext, nonce)| {
                let p = Provider::parse(&provider)?;
                let synced = synced.and_then(|t| time::OffsetDateTime::from_unix_timestamp(t).ok());
                Some(ConnectedRow {
                    key: p.as_str(),
                    name: crate::dashboard::provider_name(p.as_str()),
                    hint: state
                        .vault
                        .decrypt(&ciphertext, &nonce)
                        .map(|k| key_hint(&k))
                        .unwrap_or_default(),
                    synced: synced.map_or_else(
                        || "Importing the last 90 days".into(),
                        |t| format!("Last synced {}", crate::dashboard::ago(t, now)),
                    ),
                    error: error.unwrap_or_default(),
                })
            })
            .collect(),
        payments: group(totals.payments),
        revenue: money(totals.revenue_usd),
        zero: totals.revenue_usd == 0.0,
        attributed,
    }))
}

pub async fn payments_step(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Query(q): Query<ProviderQuery>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let connected = match connected_stats(&state, &site).await {
        Ok(c) => c,
        Err(code) => return code.into_response(),
    };
    let want = q.provider.as_deref().and_then(Provider::parse);
    let replace = want.filter(|_| q.replace.is_some());
    let done = done(&state, &site).await;
    render(PaymentsStep {
        done,
        ..payments_page(site, connected, want, replace, None)
    })
}

#[derive(Deserialize)]
pub struct ConnectInput {
    provider: String,
    key: String,
    store: Option<String>,
}

pub async fn connect_payments(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
    Form(input): Form<ConnectInput>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(provider) = Provider::parse(&input.provider) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let key = input.key.trim();
    let store = input.store.as_deref().and_then(crate::providers::store_url);
    let result = if key.is_empty() {
        Err(anyhow::anyhow!("Paste your key first."))
    } else if provider.needs_store() && store.is_none() {
        Err(anyhow::anyhow!(
            "Enter your store's address, starting with https://."
        ))
    } else {
        sync::add_integration(&state, &site.id, provider, key, store.as_deref()).await
    };
    if let Err(err) = result {
        let connected = match connected_stats(&state, &site).await {
            Ok(c) => c,
            Err(code) => return code.into_response(),
        };
        let done = done(&state, &site).await;
        return render(PaymentsStep {
            done,
            ..payments_page(
                site,
                connected,
                Some(provider),
                Some(provider),
                Some(err.to_string()),
            )
        });
    }
    crate::sample::clear(&state, &site).await;
    let bg = state.clone();
    let id = site.id.clone();
    tokio::spawn(async move {
        if let Err(err) = sync::sync_site(&bg, &id).await {
            tracing::warn!(%err, site = %id, "first sync failed");
        }
    });
    Redirect::to(&format!(
        "{}?provider={}",
        sites::app_path(&site.domain, "setup/payments"),
        provider.as_str()
    ))
    .into_response()
}

#[derive(Template)]
#[template(path = "setup_checkout.html")]
struct CheckoutStep {
    step: u8,
    done: Done,
    domain: String,
    tabs: Vec<(&'static str, &'static str, bool)>,
}

pub async fn checkout_step(
    State(state): State<AppState>,
    account: Account,
    Path(domain): Path<String>,
) -> Response {
    let Some(site) = owned_site(&state, &account, &domain).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let first: Option<String> = sqlx::query_scalar(
        "SELECT provider FROM integrations WHERE site_id = ? ORDER BY created_at",
    )
    .bind(&site.id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let selected = first
        .as_deref()
        .and_then(Provider::parse)
        .unwrap_or(Provider::Stripe);
    render(CheckoutStep {
        step: 4,
        done: done(&state, &site).await,
        domain: site.domain,
        tabs: Provider::ALL
            .into_iter()
            .map(|p| {
                (
                    p.as_str(),
                    crate::dashboard::provider_name(p.as_str()),
                    p == selected,
                )
            })
            .collect(),
    })
}
