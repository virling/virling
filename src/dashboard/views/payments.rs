//! The payments list view.

use super::*;

pub struct PaymentsData {
    pub(in crate::dashboard) page: PaymentPage,
    pub(in crate::dashboard) journeys: Vec<Option<Journey>>,
    pub(in crate::dashboard) split: Vec<ProviderSplit>,
    pub(in crate::dashboard) summary: PaymentSummary,
    pub(in crate::dashboard) mrr: Option<Mrr>,
}

pub fn load_payments(
    store: &dyn EventStore,
    id: &str,
    p: &Period,
    window_days: i64,
    f: &Filter,
    now: OffsetDateTime,
) -> anyhow::Result<PaymentsData> {
    let page = store.payment_list_in(id, p, PaymentFilter::All, 10, 0, f)?;
    let journeys = page
        .rows
        .iter()
        .map(|r| store.journey(id, &r.provider, &r.provider_payment_id, window_days))
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(PaymentsData {
        page,
        journeys,
        split: store.payment_split(id, p)?,
        summary: store.payment_summary(id, p)?,
        mrr: store.mrr(id, p, now)?,
    })
}

pub struct PayRow {
    pub(in crate::dashboard) name: String,
    pub(in crate::dashboard) avatar: String,
    pub(in crate::dashboard) vid: String,
    pub(in crate::dashboard) flag: String,
    pub(in crate::dashboard) place: String,
    pub(in crate::dashboard) device_icon: String,
    pub(in crate::dashboard) device: String,
    pub(in crate::dashboard) src_icon: String,
    pub(in crate::dashboard) src: String,
    pub(in crate::dashboard) chan: String,
    pub(in crate::dashboard) chips: Vec<Chip>,
    pub(in crate::dashboard) wait: String,
    pub(in crate::dashboard) amount: String,
    pub(in crate::dashboard) refunded: bool,
    pub(in crate::dashboard) when: String,
    pub(in crate::dashboard) provider: &'static str,
    pub(in crate::dashboard) href: String,
}

pub struct PaymentsView {
    pub(in crate::dashboard) sum: Vec<(&'static str, String, String, bool)>,
    pub(in crate::dashboard) rows: Vec<PayRow>,
    /// Some path has two visits or more, so the credited one is worth marking.
    pub(in crate::dashboard) multi: bool,
    pub(in crate::dashboard) total: u64,
    pub(in crate::dashboard) all_href: String,
    pub(in crate::dashboard) connect_href: String,
}

/// Keys of everyone the payments view may name.
pub fn payer_keys(v: &PaymentsData) -> Vec<String> {
    v.page.rows.iter().map(super::super::payer_key).collect()
}

pub fn payments_view(
    v: PaymentsData,
    names: &Names,
    domain: &str,
    offset: UtcOffset,
) -> PaymentsView {
    let first: (u64, f64) = v
        .split
        .iter()
        .fold((0, 0.0), |a, s| (a.0 + s.first_payments, a.1 + s.first_usd));
    let renew: (u64, f64) = v
        .split
        .iter()
        .fold((0, 0.0), |a, s| (a.0 + s.renewals, a.1 + s.renewal_usd));
    let s = &v.summary;
    let gross = s.net_usd + s.refunded_usd;
    let rows: Vec<PayRow> = v
        .page
        .rows
        .iter()
        .zip(&v.journeys)
        .map(|(p, j)| {
            let j = j.as_ref();
            let (src, chan) = source_of(p);
            let who = names.get(&super::super::payer_key(p));
            PayRow {
                name: who.name,
                avatar: who.avatar,
                vid: p
                    .visitor
                    .as_deref()
                    .map(|v| {
                        v.chars()
                            .rev()
                            .take(8)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect()
                    })
                    .unwrap_or_default(),
                flag: j
                    .and_then(|j| j.country.as_deref())
                    .map(icons::flag)
                    .unwrap_or_default(),
                place: j
                    .and_then(|j| j.country.as_deref())
                    .map(icons::country)
                    .unwrap_or_default(),
                device_icon: j
                    .and_then(|j| j.device.as_deref())
                    .map(icons::device)
                    .unwrap_or_default(),
                device: j
                    .and_then(|j| j.device.clone())
                    .filter(|d| d != "Unknown")
                    .unwrap_or_default(),
                src_icon: icons::source(&src, 16),
                chan: if chan == src { String::new() } else { chan },
                src,
                chips: path_chips(j)
                    .into_iter()
                    .map(|mut c| {
                        if c.icon.is_empty() && c.label.starts_with('/') {
                            c.icon = icons::glyph("page", 14, "var(--ink-2)");
                        }
                        c
                    })
                    .collect(),
                wait: p
                    .first_touch
                    .as_ref()
                    .map(|f| since(p.ts - f.ts))
                    .unwrap_or_default(),
                amount: amount(p),
                refunded: p.status == "refunded",
                when: local(p.ts, offset),
                provider: provider_name(&p.provider),
                href: format!(
                    "{}/{}/{}",
                    sites::app_path(domain, "payments"),
                    p.provider,
                    p.provider_payment_id
                ),
            }
        })
        .collect();
    PaymentsView {
        sum: if s.payments == 0 {
            Vec::new()
        } else {
            vec![
                (
                    "From new customers",
                    money(first.1),
                    plural(first.0, "first payment"),
                    false,
                ),
                (
                    "From renewals",
                    money(renew.1),
                    if renew.0 == 0 {
                        "none yet".into()
                    } else {
                        plural(renew.0, "payment")
                    },
                    false,
                ),
                (
                    "Refunded",
                    if s.refunded_usd > 0.0 {
                        format!("-{}", money(s.refunded_usd))
                    } else {
                        "$0".into()
                    },
                    if s.refunded == 0 {
                        "no refunds".into()
                    } else {
                        format!(
                            "{}, {:.1}% of revenue",
                            plural(s.refunded, "refund"),
                            if gross > 0.0 {
                                s.refunded_usd / gross * 100.0
                            } else {
                                0.0
                            }
                        )
                    },
                    s.refunded_usd > 0.0,
                ),
                match &v.mrr {
                    Some(m) => (
                        "MRR",
                        money(m.usd),
                        plural(m.customers, "paying customer"),
                        false,
                    ),
                    None => (
                        "Customers",
                        group(s.customers),
                        "paid in this range".into(),
                        false,
                    ),
                },
            ]
        },
        multi: rows
            .iter()
            .any(|r| r.chips.iter().filter(|c| !c.label.starts_with('/')).count() > 1),
        rows,
        total: v.page.total,
        all_href: sites::app_path(domain, "payments"),
        connect_href: sites::app_path(domain, "setup/payments"),
    }
}
