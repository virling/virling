use std::collections::{BTreeMap, HashMap};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{Fetched, MAX_SUBSCRIPTION_PAGES, Page, Subscription, VID_KEYS, months};
use crate::events::TRIAL;

const API: &str = "https://api.stripe.com/v1";
const API_VERSION: &str = "2026-09-30.endive";
const PAGE_SIZE: &str = "100";
const BACKFILL_SECS: i64 = 90 * 86_400;
// Re-read this many seconds below the newest object seen, in case Stripe lists one late.
const OVERLAP_SECS: i64 = 60;
const REJECTED: &str =
    "Stripe rejected this key. Check it was copied in full and has not been deleted or rolled.";
const EVENT_TYPES: [&str; 7] = [
    "charge.succeeded",
    "charge.failed",
    "charge.captured",
    "charge.refunded",
    "charge.refund.updated",
    "charge.dispute.closed",
    "checkout.session.completed",
];

pub async fn check_key(client: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    if let Some(msg) = key_format_error(key) {
        anyhow::bail!(msg);
    }
    let query = [
        ("limit", "1".into()),
        ("expand[]", "data.payment_intent".into()),
    ];
    let resp = request(client, key, "/charges", &query).await?;
    match resp.status().as_u16() {
        200..=299 => Ok(()),
        401 => anyhow::bail!(REJECTED),
        403 => anyhow::bail!(
            "This key cannot read Charges or PaymentIntents. Give it read access to Events, Checkout Sessions, Charges, PaymentIntents, Invoices, Subscriptions and Customers."
        ),
        code => anyhow::bail!("Stripe returned an unexpected error ({code}). Try again shortly."),
    }
}

fn key_format_error(key: &str) -> Option<&'static str> {
    if key.starts_with("sk_") {
        Some("Use a restricted read-only key, not a secret key.")
    } else if key.starts_with("rk_live_") || key.starts_with("rk_test_") {
        None
    } else {
        Some(
            "That does not look like a Stripe restricted key. It should start with rk_live_ or rk_test_.",
        )
    }
}

/// Each round sweeps Charges newest-first down to a floor, then Events (refunds, disputes, late settlements) since their own floor, then raises both floors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Cursor {
    phase: Phase,
    charges: Sweep,
    events: Sweep,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Charges,
    Events,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Sweep {
    floor: i64,
    after: Option<String>,
    next_floor: Option<i64>,
}

impl Sweep {
    fn new(floor: i64) -> Self {
        Sweep {
            floor,
            after: None,
            next_floor: None,
        }
    }

    /// Records one newest-first page; returns true when the sweep is finished.
    fn advance(&mut self, newest: Option<i64>, last_id: Option<&str>, has_more: bool) -> bool {
        if self.after.is_none() {
            self.next_floor = newest.map(|t| (t - OVERLAP_SECS).max(self.floor));
        }
        match last_id {
            Some(id) if has_more => {
                self.after = Some(id.to_string());
                false
            }
            _ => {
                self.floor = self.next_floor.take().unwrap_or(self.floor);
                self.after = None;
                true
            }
        }
    }
}

pub async fn fetch(
    client: &reqwest::Client,
    key: &str,
    cursor: Option<&str>,
) -> anyhow::Result<Page> {
    let mut cur = match cursor {
        Some(c) => serde_json::from_str(c)?,
        None => {
            let now = OffsetDateTime::now_utc().unix_timestamp();
            Cursor {
                phase: Phase::Charges,
                charges: Sweep::new(now - BACKFILL_SECS),
                events: Sweep::new(now - OVERLAP_SECS),
            }
        }
    };
    let mut payments = Vec::new();
    let mut names = HashMap::new();
    let more = match cur.phase {
        Phase::Charges => {
            let mut query = vec![("created[gte]", cur.charges.floor.to_string())];
            query.extend(page_query(cur.charges.after.as_deref()));
            query.push(("expand[]", "data.payment_intent".into()));
            let list: List<Charge> = get(client, key, "/charges", &query).await?;
            for charge in &list.data {
                payments.extend(resolve(client, key, charge, 0, &mut names).await?);
            }
            let done = cur.charges.advance(
                list.data.first().map(|c| c.created),
                list.data.last().map(|c| c.id.as_str()),
                list.has_more,
            );
            if done {
                cur.phase = Phase::Events;
            }
            true
        }
        Phase::Events => {
            let mut query = vec![("created[gte]", cur.events.floor.to_string())];
            query.extend(page_query(cur.events.after.as_deref()));
            query.extend(EVENT_TYPES.iter().map(|t| ("types[]", t.to_string())));
            let list: List<Event> = get(client, key, "/events", &query).await?;
            payments.extend(trial_starts(&list.data));
            for (id, lost) in charges_to_refetch(&list.data, cur.charges.floor) {
                let path = format!("/charges/{id}");
                let expand = [("expand[]", "payment_intent".into())];
                let charge: Charge = get(client, key, &path, &expand).await?;
                payments.extend(resolve(client, key, &charge, lost, &mut names).await?);
            }
            let done = cur.events.advance(
                list.data.first().map(|e| e.created),
                list.data.last().map(|e| e.id.as_str()),
                list.has_more,
            );
            if done {
                cur.phase = Phase::Charges;
            }
            !done
        }
    };
    Ok(Page {
        payments,
        cursor: Some(serde_json::to_string(&cur)?),
        more,
    })
}

/// Lists every subscription newest first; None when the key lacks Subscriptions read access.
pub async fn subscriptions(
    client: &reqwest::Client,
    key: &str,
) -> anyhow::Result<Option<Vec<Subscription>>> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_SUBSCRIPTION_PAGES {
        let mut query = page_query(after.as_deref());
        query.push(("status", "all".into()));
        let resp = request(client, key, "/subscriptions", &query).await?;
        if resp.status().as_u16() == 403 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            anyhow::bail!("Stripe /subscriptions returned {}", resp.status());
        }
        let list: List<StripeSubscription> = resp.json().await?;
        after = list.data.last().map(|s| s.id.clone());
        out.extend(list.data.iter().filter_map(to_subscription));
        if !list.has_more || after.is_none() {
            break;
        }
    }
    Ok(Some(out))
}

/// Active, trialing and past_due (Stripe is still retrying) are live; a cancel at period end stays active until then.
fn to_subscription(s: &StripeSubscription) -> Option<Subscription> {
    let (amount, interval, interval_count) = match price_of(s) {
        Some((a, i, n)) => (Some(a), Some(i), n),
        None => (None, None, 1),
    };
    Some(Subscription {
        subscription_id: s.id.clone(),
        customer_id: s.customer.clone()?,
        status: s.status.clone(),
        live: matches!(s.status.as_str(), "active" | "trialing" | "past_due"),
        ends_at: None,
        amount,
        currency: s.currency.clone(),
        interval,
        interval_count,
        mrr_usd: None,
    })
}

/// Every item's price per the first item's billing period; None when an item has no fixed recurring price.
fn price_of(s: &StripeSubscription) -> Option<(i64, String, i64)> {
    let items = &s.items.as_ref()?.data;
    let first = items.first()?.price.as_ref()?.recurring.as_ref()?;
    let mut monthly = 0.0;
    for item in items {
        let price = item.price.as_ref()?;
        let r = price.recurring.as_ref()?;
        monthly += (price.unit_amount? * item.quantity.unwrap_or(1)) as f64
            / months(&r.interval, r.interval_count)?;
    }
    let per = months(&first.interval, first.interval_count)?;
    Some((
        (monthly * per).round() as i64,
        first.interval.clone(),
        first.interval_count,
    ))
}

fn page_query(after: Option<&str>) -> Vec<(&'static str, String)> {
    let mut query = vec![("limit", PAGE_SIZE.to_string())];
    if let Some(after) = after {
        query.push(("starting_after", after.to_string()));
    }
    query
}

/// Charge ids an event changed, with any lost-dispute amount; charges at or above the floor are left to the next sweep.
fn charges_to_refetch(events: &[Event], charge_floor: i64) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    for event in events {
        let obj = &event.data.object;
        let (id, lost) = match (obj.object.as_str(), &obj.charge) {
            ("charge", _) if obj.created.is_some_and(|c| c >= charge_floor) => continue,
            ("charge", _) => (obj.id.clone(), 0),
            ("refund", Some(c)) => (c.clone(), 0),
            ("dispute", Some(c)) if obj.status.as_deref() == Some("lost") => {
                (c.clone(), obj.amount)
            }
            ("dispute", Some(c)) => (c.clone(), 0),
            _ => continue,
        };
        let entry = out.entry(id).or_insert(0);
        *entry = (*entry).max(lost);
    }
    out
}

/// The invoice a charge paid, through its PaymentIntent's invoice payment.
async fn invoice_of(
    client: &reqwest::Client,
    key: &str,
    charge: &Charge,
) -> anyhow::Result<Option<Invoice>> {
    let Some(pi) = &charge.payment_intent else {
        return Ok(None);
    };
    let query = [
        ("payment[type]", "payment_intent".into()),
        ("payment[payment_intent]", pi.id()),
        ("expand[]", "data.invoice".into()),
        ("limit", "1".into()),
    ];
    let list: List<InvoicePayment> = get(client, key, "/invoice_payments", &query).await?;
    Ok(list.data.into_iter().next().map(|p| p.invoice))
}

/// Subscription checkouts that charged nothing, like a free trial, as anchors for the subscription's later charges.
fn trial_starts(events: &[Event]) -> Vec<Fetched> {
    events
        .iter()
        .map(|e| &e.data.object)
        .filter(|o| o.object == "checkout.session" && o.mode.as_deref() == Some("subscription"))
        .filter(|o| o.amount_total == Some(0))
        .filter_map(|o| {
            Some(Fetched {
                provider_payment_id: o.id.clone(),
                ts: OffsetDateTime::from_unix_timestamp(o.created?).ok()?,
                amount: 0,
                currency: o.currency.clone().unwrap_or_default(),
                refunded: 0,
                status: TRIAL.into(),
                visitor_id: meta_vid(&o.metadata)
                    .or_else(|| non_empty(o.client_reference_id.as_ref())),
                customer_id: o.customer.clone(),
                is_renewal: false,
                plan: None,
                email: None,
            })
        })
        .collect()
}

/// Name of an invoice's first product, looked up once per product; None when the key may not read products.
async fn invoice_plan(
    client: &reqwest::Client,
    key: &str,
    invoice: Option<&Invoice>,
    names: &mut HashMap<String, Option<String>>,
) -> anyhow::Result<Option<String>> {
    let Some(product) = invoice.and_then(Invoice::product) else {
        return Ok(None);
    };
    if !names.contains_key(&product) {
        let resp = request(client, key, &format!("/products/{product}"), &[]).await?;
        let name = match resp.status().is_success() {
            true => Some(resp.json::<Product>().await?.name),
            false => None,
        };
        names.insert(product.clone(), name);
    }
    Ok(names[&product].clone())
}

/// Looks up the Checkout Session only when the charge itself carries no visitor ID.
async fn resolve(
    client: &reqwest::Client,
    key: &str,
    charge: &Charge,
    lost: i64,
    names: &mut HashMap<String, Option<String>>,
) -> anyhow::Result<Option<Fetched>> {
    if to_fetched(charge, None, None, lost).is_none() {
        return Ok(None);
    }
    let invoice = invoice_of(client, key, charge).await?;
    let Some(mut fetched) = to_fetched(charge, invoice.as_ref(), None, lost) else {
        return Ok(None);
    };
    fetched.plan = invoice_plan(client, key, invoice.as_ref(), names).await?;
    if meta_vid(&charge.metadata).is_some() || fetched.is_renewal || fetched.status == "failed" {
        return Ok(Some(fetched));
    }
    let filter = match &invoice {
        Some(inv) if inv.billing_reason.as_deref() == Some("subscription_create") => {
            inv.subscription().map(|s| ("subscription", s))
        }
        Some(_) => None,
        None => charge
            .payment_intent
            .as_ref()
            .map(|p| ("payment_intent", p.id())),
    };
    let Some(filter) = filter else {
        return Ok(Some(fetched));
    };
    let query = [
        filter,
        ("limit", "1".into()),
        ("expand[]", "data.line_items".into()),
    ];
    let list: List<Session> = get(client, key, "/checkout/sessions", &query).await?;
    let session = list.data.first();
    Ok(
        to_fetched(charge, invoice.as_ref(), session, lost).map(|f| Fetched {
            plan: fetched.plan.or_else(|| session.and_then(Session::plan)),
            ..f
        }),
    )
}

/// Maps a charge to a payment; None while it is pending or uncaptured.
fn to_fetched(
    charge: &Charge,
    invoice: Option<&Invoice>,
    session: Option<&Session>,
    lost: i64,
) -> Option<Fetched> {
    let status = match charge.status.as_str() {
        "failed" => "failed",
        "succeeded" if charge.captured => "paid",
        _ => return None,
    };
    let refunded = if status == "failed" {
        0
    } else {
        // A partial capture leaves the uncaptured rest out of amount_refunded.
        (charge.amount - charge.amount_captured + charge.amount_refunded + lost).min(charge.amount)
    };
    let status = match refunded {
        0 => status,
        r if r >= charge.amount => "refunded",
        _ => "partially_refunded",
    };
    let billing_reason = invoice.and_then(|i| i.billing_reason.as_deref());
    Some(Fetched {
        provider_payment_id: charge.id.clone(),
        ts: OffsetDateTime::from_unix_timestamp(charge.created).ok()?,
        amount: charge.amount,
        currency: charge.currency.to_ascii_lowercase(),
        refunded,
        status: status.to_string(),
        visitor_id: meta_vid(&charge.metadata)
            .or_else(|| session.and_then(session_visitor))
            .or_else(|| charge.payment_intent.as_ref().and_then(intent_visitor)),
        customer_id: charge.customer.clone(),
        is_renewal: matches!(
            billing_reason,
            Some("subscription_cycle" | "subscription_update")
        ),
        plan: None,
        email: charge
            .billing_details
            .as_ref()
            .and_then(|b| non_empty(b.email.as_ref()))
            .or_else(|| non_empty(charge.receipt_email.as_ref())),
    })
}

fn session_visitor(session: &Session) -> Option<String> {
    meta_vid(&session.metadata).or_else(|| non_empty(session.client_reference_id.as_ref()))
}

fn intent_visitor(intent: &IntentRef) -> Option<String> {
    match intent {
        IntentRef::Expanded(pi) => meta_vid(&pi.metadata),
        IntentRef::Id(_) => None,
    }
}

fn non_empty(s: Option<&String>) -> Option<String> {
    s.filter(|s| !s.is_empty()).cloned()
}

fn meta_vid(m: &HashMap<String, String>) -> Option<String> {
    VID_KEYS.iter().find_map(|k| non_empty(m.get(*k)))
}

async fn request(
    client: &reqwest::Client,
    key: &str,
    path: &str,
    query: &[(&str, String)],
) -> anyhow::Result<reqwest::Response> {
    Ok(client
        .get(format!("{API}{path}"))
        .bearer_auth(key)
        .header("Stripe-Version", API_VERSION)
        .query(query)
        .send()
        .await?)
}

async fn get<T: DeserializeOwned>(
    client: &reqwest::Client,
    key: &str,
    path: &str,
    query: &[(&str, String)],
) -> anyhow::Result<T> {
    let resp = request(client, key, path, query).await?;
    let status = resp.status();
    if !status.is_success() {
        anyhow::bail!(failure(path, status, resp.text().await?));
    }
    Ok(resp.json().await?)
}

/// Readable error for a failed Stripe call.
fn failure(path: &str, status: reqwest::StatusCode, body: String) -> String {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return REJECTED.into();
    }
    let message = serde_json::from_str::<ErrorBody>(&body)
        .ok()
        .and_then(|b| b.error.message)
        .unwrap_or(body);
    format!("Stripe {path} returned {status}: {message}")
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct List<T> {
    data: Vec<T>,
    has_more: bool,
}

#[derive(Debug, Deserialize)]
struct Charge {
    id: String,
    amount: i64,
    amount_captured: i64,
    amount_refunded: i64,
    currency: String,
    created: i64,
    customer: Option<String>,
    status: String,
    captured: bool,
    #[serde(default)]
    metadata: HashMap<String, String>,
    payment_intent: Option<IntentRef>,
    billing_details: Option<BillingDetails>,
    receipt_email: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BillingDetails {
    email: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum IntentRef {
    Id(String),
    Expanded(PaymentIntent),
}

impl IntentRef {
    fn id(&self) -> String {
        match self {
            IntentRef::Id(id) => id.clone(),
            IntentRef::Expanded(pi) => pi.id.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct PaymentIntent {
    id: String,
    #[serde(default)]
    metadata: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct InvoicePayment {
    invoice: Invoice,
}

#[derive(Debug, Deserialize)]
struct Invoice {
    billing_reason: Option<String>,
    parent: Option<InvoiceParent>,
    lines: Option<List<InvoiceLine>>,
}

#[derive(Debug, Deserialize)]
struct InvoiceLine {
    pricing: Option<Pricing>,
}

#[derive(Debug, Deserialize)]
struct Pricing {
    price_details: Option<PriceDetails>,
}

#[derive(Debug, Deserialize)]
struct PriceDetails {
    product: String,
}

#[derive(Debug, Deserialize)]
struct Product {
    name: String,
}

#[derive(Debug, Deserialize)]
struct InvoiceParent {
    subscription_details: Option<SubscriptionDetails>,
}

#[derive(Debug, Deserialize)]
struct SubscriptionDetails {
    subscription: Option<String>,
}

impl Invoice {
    fn subscription(&self) -> Option<String> {
        self.parent
            .as_ref()?
            .subscription_details
            .as_ref()?
            .subscription
            .clone()
    }

    fn product(&self) -> Option<String> {
        self.lines
            .as_ref()?
            .data
            .iter()
            .find_map(|l| Some(l.pricing.as_ref()?.price_details.as_ref()?.product.clone()))
    }
}

#[derive(Debug, Deserialize)]
struct Session {
    client_reference_id: Option<String>,
    #[serde(default)]
    metadata: HashMap<String, String>,
    line_items: Option<List<SessionLine>>,
}

#[derive(Debug, Deserialize)]
struct SessionLine {
    description: Option<String>,
}

impl Session {
    fn plan(&self) -> Option<String> {
        let lines = &self.line_items.as_ref()?.data;
        lines.iter().find_map(|l| non_empty(l.description.as_ref()))
    }
}

#[derive(Debug, Deserialize)]
struct StripeSubscription {
    id: String,
    customer: Option<String>,
    status: String,
    currency: Option<String>,
    items: Option<Items>,
}

#[derive(Debug, Deserialize)]
struct Items {
    data: Vec<Item>,
}

#[derive(Debug, Deserialize)]
struct Item {
    quantity: Option<i64>,
    price: Option<Price>,
}

#[derive(Debug, Deserialize)]
struct Price {
    unit_amount: Option<i64>,
    recurring: Option<Recurring>,
}

#[derive(Debug, Deserialize)]
struct Recurring {
    interval: String,
    interval_count: i64,
}

#[derive(Debug, Deserialize)]
struct Event {
    id: String,
    created: i64,
    data: EventData,
}

#[derive(Debug, Deserialize)]
struct EventData {
    object: EventObject,
}

/// Fields of the charge, refund, dispute and checkout session objects these events carry.
#[derive(Debug, Deserialize)]
struct EventObject {
    id: String,
    object: String,
    created: Option<i64>,
    charge: Option<String>,
    #[serde(default)]
    amount: i64,
    status: Option<String>,
    mode: Option<String>,
    amount_total: Option<i64>,
    currency: Option<String>,
    customer: Option<String>,
    client_reference_id: Option<String>,
    #[serde(default)]
    metadata: HashMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{Provider, e2e};

    fn charge(id: &str) -> Charge {
        let list: List<Charge> =
            serde_json::from_str(include_str!("fixtures/stripe_charges.json")).unwrap();
        assert!(!list.has_more);
        list.data.into_iter().find(|c| c.id == id).unwrap()
    }

    /// The invoice the fixture invoice payments link to the charge's PaymentIntent.
    fn invoice(c: &Charge) -> Option<Invoice> {
        let pi = c.payment_intent.as_ref()?.id();
        let list: serde_json::Value =
            serde_json::from_str(include_str!("fixtures/stripe_invoice_payments.json")).unwrap();
        let item = list["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["payment"]["payment_intent"] == pi.as_str())?;
        Some(
            serde_json::from_value::<InvoicePayment>(item.clone())
                .unwrap()
                .invoice,
        )
    }

    fn fetched(c: &Charge, session: Option<&Session>, lost: i64) -> Option<Fetched> {
        to_fetched(c, invoice(c).as_ref(), session, lost)
    }

    fn sessions() -> Vec<Session> {
        let list: List<Session> =
            serde_json::from_str(include_str!("fixtures/stripe_checkout_sessions.json")).unwrap();
        list.data
    }

    #[test]
    fn plain_charge() {
        let f = fetched(&charge("ch_3MmlLrLkdIwHu7ix0snN0B15"), None, 0).unwrap();
        assert_eq!(f.provider_payment_id, "ch_3MmlLrLkdIwHu7ix0snN0B15");
        assert_eq!(f.ts.unix_timestamp(), 1679090539);
        assert_eq!(f.amount, 1099);
        assert_eq!(f.currency, "usd");
        assert_eq!(f.refunded, 0);
        assert_eq!(f.status, "paid");
        assert_eq!(f.visitor_id, None);
        assert_eq!(f.customer_id, None);
        assert!(!f.is_renewal);
    }

    #[test]
    fn refunded_charges() {
        let full = fetched(&charge("ch_3NrefundFull0000000000"), None, 0).unwrap();
        assert_eq!((full.refunded, full.status.as_str()), (2000, "refunded"));
        let part = fetched(&charge("ch_3NrefundPart0000000000"), None, 0).unwrap();
        assert_eq!(
            (part.refunded, part.status.as_str()),
            (500, "partially_refunded")
        );
        assert_eq!(part.currency, "eur");
        let capture = fetched(&charge("ch_3NpartialCapture00000"), None, 0).unwrap();
        assert_eq!(
            (capture.amount, capture.refunded, capture.status.as_str()),
            (2000, 500, "partially_refunded")
        );
    }

    #[test]
    fn lost_dispute_counts_as_refunded() {
        let f = fetched(&charge("ch_3MmlLrLkdIwHu7ix0snN0B15"), None, 1099).unwrap();
        assert_eq!((f.refunded, f.status.as_str()), (1099, "refunded"));
    }

    #[test]
    fn payer_email_from_billing_details_or_receipt() {
        let mut c = charge("ch_3NmetadataVid000000000");
        assert_eq!(fetched(&c, None, 0).unwrap().email, None);
        c.receipt_email = Some("Receipt@Example.com".into());
        assert_eq!(
            fetched(&c, None, 0).unwrap().email.as_deref(),
            Some("Receipt@Example.com")
        );
        c.billing_details = Some(BillingDetails {
            email: Some("pay@example.com".into()),
        });
        assert_eq!(
            fetched(&c, None, 0).unwrap().email.as_deref(),
            Some("pay@example.com")
        );
    }

    #[test]
    fn client_reference_id_from_checkout_session() {
        let c = charge("ch_3NcheckoutLink00000000");
        let f = fetched(&c, sessions().first(), 0).unwrap();
        assert_eq!(f.visitor_id.as_deref(), Some("v_4f2a9c1e"));
        assert_eq!(f.customer_id.as_deref(), Some("cus_NffrFeUfNV2Hib"));
        assert_eq!(
            c.payment_intent.map(|p| p.id()).as_deref(),
            Some("pi_3NcheckoutLink00000000")
        );
    }

    #[test]
    fn plan_from_invoice_product_or_checkout_line() {
        let create = invoice(&charge("ch_3NsubCreate00000000000")).unwrap();
        assert_eq!(create.product().as_deref(), Some("prod_NproPlan0000"));
        let s = sessions();
        assert_eq!(s[0].plan().as_deref(), Some("Lifetime license"));
        assert_eq!(s[1].plan(), None);
    }

    #[test]
    fn session_metadata_beats_client_reference_id() {
        let s = sessions();
        assert_eq!(session_visitor(&s[1]).as_deref(), Some("v_meta_session"));
    }

    #[test]
    fn metadata_virling_vid_on_charge() {
        let c = charge("ch_3NmetadataVid000000000");
        let f = fetched(&c, sessions().first(), 0).unwrap();
        assert_eq!(f.visitor_id.as_deref(), Some("v_from_charge_meta"));
    }

    #[test]
    fn compat_metadata_key_is_a_fallback() {
        let mut c = charge("ch_3NmetadataVid000000000");
        c.metadata.remove("virling_vid");
        c.metadata
            .insert("datafast_visitor_id".into(), "v_alias".into());
        let f = fetched(&c, None, 0).unwrap();
        assert_eq!(f.visitor_id.as_deref(), Some("v_alias"));
        c.metadata.insert("virling_vid".into(), "v_own".into());
        let f = fetched(&c, None, 0).unwrap();
        assert_eq!(f.visitor_id.as_deref(), Some("v_own"));
    }

    #[test]
    fn payment_intent_metadata_is_last_resort() {
        let c = charge("ch_3NintentMeta0000000000");
        assert_eq!(
            c.payment_intent.as_ref().unwrap().id(),
            "pi_3NintentMeta0000000000"
        );
        let f = fetched(&c, None, 0).unwrap();
        assert_eq!(f.visitor_id.as_deref(), Some("v_from_intent_meta"));
        let f = fetched(&c, sessions().first(), 0).unwrap();
        assert_eq!(f.visitor_id.as_deref(), Some("v_4f2a9c1e"));
    }

    #[test]
    fn renewal_invoice() {
        let renewal = fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap();
        assert!(renewal.is_renewal);
        assert_eq!(renewal.customer_id.as_deref(), Some("cus_NffrFeUfNV2Hib"));
        let first = charge("ch_3NsubCreate00000000000");
        assert!(!fetched(&first, None, 0).unwrap().is_renewal);
        assert_eq!(
            invoice(&first).unwrap().subscription().as_deref(),
            Some("sub_1MowQVLkdIwHu7ixeRlqHVzs")
        );
        assert!(invoice(&charge("ch_3NcheckoutLink00000000")).is_none());
    }

    fn upgrade() -> Fetched {
        let mut c = charge("ch_3NrenewalCycle00000000");
        c.id = "ch_3NsubUpdate00000000000".into();
        c.created -= 30 * 86_400;
        let mut inv = invoice(&c).unwrap();
        inv.billing_reason = Some("subscription_update".into());
        to_fetched(&c, Some(&inv), None, 0).unwrap()
    }

    #[test]
    fn renewals_and_upgrades_keep_the_first_channel() {
        let first = charge("ch_3NsubCreate00000000000");
        let payments = vec![
            fetched(&first, sessions().first(), 0).unwrap(),
            upgrade(),
            fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap(),
        ];
        assert_eq!(payments[0].visitor_id.as_deref(), Some("v_4f2a9c1e"));
        assert!(payments[1..].iter().all(|p| p.visitor_id.is_none()));
        e2e::site(Provider::Stripe, payments, "v_4f2a9c1e").assert_all_reddit();
    }

    #[test]
    fn failed_first_attempt_is_not_the_first_payment() {
        let mut failed = charge("ch_3NsubCreate00000000000");
        failed.id = "ch_3NsubCreateFailed00000".into();
        failed.status = "failed".into();
        failed.created -= 3600;
        let payments = vec![
            fetched(&failed, None, 0).unwrap(),
            fetched(&charge("ch_3NsubCreate00000000000"), sessions().first(), 0).unwrap(),
            fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap(),
        ];
        let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
        let renewal = site.touch("ch_3NrenewalCycle00000000");
        assert_eq!(renewal.map(|t| t.session_id).as_deref(), Some("reddit"));
    }

    #[test]
    fn renewal_without_attributed_first_or_customer_is_unattributed() {
        let first = charge("ch_3NsubCreate00000000000");
        let renewal = charge("ch_3NrenewalCycle00000000");
        let payments = vec![
            fetched(&first, None, 0).unwrap(),
            fetched(&renewal, None, 0).unwrap(),
        ];
        let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
        assert_eq!(site.touch("ch_3NsubCreate00000000000"), None);
        assert_eq!(site.touch("ch_3NrenewalCycle00000000"), None);

        let mut orphan = charge("ch_3NrenewalCycle00000000");
        orphan.customer = None;
        let payments = vec![
            fetched(&first, sessions().first(), 0).unwrap(),
            fetched(&orphan, None, 0).unwrap(),
        ];
        let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
        assert!(site.touch("ch_3NsubCreate00000000000").is_some());
        assert_eq!(site.touch("ch_3NrenewalCycle00000000"), None);
    }

    #[test]
    fn free_trial_checkout_credits_the_first_charge() {
        let list: List<Event> =
            serde_json::from_str(include_str!("fixtures/stripe_events.json")).unwrap();
        let trials = trial_starts(&list.data);
        assert_eq!(trials.len(), 1);
        assert_eq!(
            (
                trials[0].status.as_str(),
                trials[0].amount,
                trials[0].visitor_id.as_deref()
            ),
            (TRIAL, 0, Some("v_4f2a9c1e"))
        );
        let first = fetched(&charge("ch_3NrenewalCycle00000000"), None, 0).unwrap();
        assert!(first.is_renewal && first.visitor_id.is_none());
        let payments = trials.into_iter().chain([first]).collect();
        let site = e2e::site(Provider::Stripe, payments, "v_4f2a9c1e");
        site.assert_all_reddit();
        assert_eq!(site.payments(), 1, "the trial start is not a payment");
    }

    #[test]
    fn failed_pending_and_uncaptured() {
        let failed = fetched(&charge("ch_3Nfailed000000000000000"), None, 0).unwrap();
        assert_eq!((failed.status.as_str(), failed.refunded), ("failed", 0));
        assert!(fetched(&charge("ch_3Npending00000000000000"), None, 0).is_none());
        assert!(fetched(&charge("ch_3Nuncaptured0000000000"), None, 0).is_none());
    }

    #[test]
    fn events_pick_changed_charges() {
        let list: List<Event> =
            serde_json::from_str(include_str!("fixtures/stripe_events.json")).unwrap();
        let ids = charges_to_refetch(&list.data, 1_690_000_000);
        let expected: BTreeMap<String, i64> = [
            ("ch_1AZtxr2eZvKYlo2CJDX8whov".to_string(), 1000),
            ("ch_3NrefundFull0000000000".to_string(), 0),
            ("ch_3NwonDispute0000000000".to_string(), 0),
        ]
        .into();
        assert_eq!(ids, expected);
    }

    #[test]
    fn sweep_pages_then_raises_floor() {
        let mut s = Sweep::new(1000);
        assert!(!s.advance(Some(5000), Some("ch_b"), true));
        assert_eq!(s.after.as_deref(), Some("ch_b"));
        assert!(s.advance(Some(3000), Some("ch_a"), false));
        assert_eq!(s, Sweep::new(5000 - OVERLAP_SECS));
        assert!(s.advance(None, None, false));
        assert_eq!(s.floor, 5000 - OVERLAP_SECS);
    }

    #[test]
    fn cursor_round_trips() {
        let c = Cursor {
            phase: Phase::Events,
            charges: Sweep::new(1),
            events: Sweep {
                floor: 2,
                after: Some("evt_1".into()),
                next_floor: Some(3),
            },
        };
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Cursor>(&s).unwrap(), c);
    }

    #[test]
    fn subscription_status_decides_live() {
        let list: List<StripeSubscription> =
            serde_json::from_str(include_str!("fixtures/stripe_subscriptions.json")).unwrap();
        let subs: Vec<(String, bool)> = list
            .data
            .iter()
            .filter_map(to_subscription)
            .map(|s| (s.status, s.live))
            .collect();
        assert_eq!(
            subs,
            [
                ("active".to_string(), true),
                ("trialing".to_string(), true),
                ("past_due".to_string(), true),
                ("canceled".to_string(), false),
                ("unpaid".to_string(), false),
                ("incomplete_expired".to_string(), false),
                ("paused".to_string(), false),
            ]
        );
        let first = to_subscription(&list.data[0]).unwrap();
        assert_eq!(first.customer_id, "cus_NffrFeUfNV2Hib");
        assert_eq!(first.ends_at, None);
        // 29.00 a month plus three seats at 120.00 a year: 59.00 a month, billed monthly.
        assert_eq!(
            (
                first.amount,
                first.currency.as_deref(),
                first.interval.as_deref()
            ),
            (Some(5900), Some("eur"), Some("month"))
        );
        assert_eq!(first.monthly(), Some(5900.0));
        let quarterly = to_subscription(&list.data[1]).unwrap();
        assert_eq!(
            (quarterly.amount, quarterly.interval_count),
            (Some(9000), 3)
        );
        assert_eq!(quarterly.monthly(), Some(3000.0));
        let metered = to_subscription(&list.data[2]).unwrap();
        assert_eq!((metered.amount, metered.monthly()), (None, None));
        assert_eq!(to_subscription(&list.data[3]).unwrap().amount, None);
    }

    #[test]
    fn rejects_wrong_keys() {
        assert_eq!(
            key_format_error("sk_live_abc"),
            Some("Use a restricted read-only key, not a secret key.")
        );
        assert!(key_format_error("pk_live_abc").is_some());
        assert!(key_format_error("rk_live_abc").is_none());
        assert!(key_format_error("rk_test_abc").is_none());
    }

    #[test]
    fn revoked_key_reads_like_connect() {
        let body = r#"{"error":{"message":"Invalid API Key provided: rk_test_****9X2b"}}"#;
        assert_eq!(
            failure("/charges", reqwest::StatusCode::UNAUTHORIZED, body.into()),
            REJECTED
        );
        assert_eq!(
            failure(
                "/charges",
                reqwest::StatusCode::TOO_MANY_REQUESTS,
                r#"{"error":{"message":"Slow down"}}"#.into()
            ),
            "Stripe /charges returned 429 Too Many Requests: Slow down"
        );
    }
}
