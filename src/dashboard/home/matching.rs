//! The matched-payments pill, its fixes and the unmatched revenue line.

use super::*;

pub(super) const SYNCING: &str = "Syncing payments…";

/// One-line code that passes the visitor ID into a provider's checkout.
fn fix_line(provider: &str) -> &'static str {
    match provider {
        "stripe" => "client_reference_id: req.cookies.virling_vid",
        "lemonsqueezy" => "checkout_data: { custom: { virling_vid: req.cookies.virling_vid } }",
        _ => "metadata: { virling_vid: req.cookies.virling_vid }",
    }
}

/// `sync` is None when no provider is connected, else whether one is still on its first sync.
pub(super) fn matching(
    split: &[ProviderSplit],
    sync: Option<bool>,
    domain: &str,
    window: i64,
) -> Matching {
    let total: u64 = split.iter().map(|s| s.first_payments + s.renewals).sum();
    let unmatched: u64 = split.iter().map(|s| s.no_visitor + s.unseen).sum();
    let matched = total - unmatched;
    let connected = sync.is_some() || total > 0;
    let syncing = sync == Some(true) && total == 0;
    let (bold, label) = if !connected {
        (String::new(), "Payments not connected".to_string())
    } else if syncing {
        (String::new(), SYNCING.to_string())
    } else if total == 0 {
        (String::new(), "No payments yet".to_string())
    } else if total < 20 {
        (
            format!("{} of {}", group(matched), group(total)),
            " payments matched".to_string(),
        )
    } else {
        (
            format!("{:.0}%", matched as f64 / total as f64 * 100.0),
            " matched".to_string(),
        )
    };
    let checkout = sites::app_path(domain, "setup/checkout");
    let mut fixes: Vec<Fix> = split
        .iter()
        .filter(|s| s.no_visitor > 0)
        .map(|s| {
            let name = provider_name(&s.provider);
            Fix {
                title: format!(
                    "{} from {name} had no visitor ID",
                    plural(s.no_visitor, "payment")
                ),
                text: format!(
                    "Your server creates these checkouts. Add one line where you call {name}:"
                ),
                code: fix_line(&s.provider).into(),
                href: checkout.clone(),
                link: String::new(),
            }
        })
        .collect();
    let unseen: u64 = split.iter().map(|s| s.unseen).sum();
    if unseen > 0 {
        fixes.push(Fix {
            title: format!("{} had a visitor ID but no visit", plural(unseen, "payment")),
            text: format!(
                "The visit was blocked by an ad blocker or came more than {window} days before paying, so it cannot be credited. These count in revenue, not in any channel."
            ),
            code: String::new(),
            href: format!(
                "{}?filter=unattributed",
                sites::app_path(domain, "payments")
            ),
            link: format!("See the {} unmatched payments", group(unmatched)),
        });
    }
    let (title, desc) = if !connected {
        (
            "Payments are not connected yet".to_string(),
            "Connect a payment provider with a read-only key so revenue can be matched to the visits that led to it.".to_string(),
        )
    } else if syncing {
        (
            SYNCING.to_string(),
            "Importing the last 90 days. Matches show up here as payments come in.".to_string(),
        )
    } else if total == 0 {
        (
            "No payments in this range".to_string(),
            "Matches show up here once a payment comes in.".to_string(),
        )
    } else if unmatched == 0 {
        (
            format!(
                "{} of {} matched to a visit",
                group(matched),
                plural(total, "payment")
            ),
            "Every payment so far has a visitor attached. Nothing to fix.".to_string(),
        )
    } else {
        (
            format!("{} of {} matched to a visit", group(matched), plural(total, "payment")),
            "Every number on this page is built on these matches. Here is what is missing and how to fix it.".to_string(),
        )
    };
    Matching {
        connected,
        syncing,
        bold,
        label,
        title,
        desc,
        fixes,
    }
}

/// Share of revenue matched to a visit and the reasons for the rest; empty when nothing is missing.
/// The share of revenue credited to a visit, with why the Unattributed rest was not; `unattributed` is that row's revenue.
pub(super) fn unmatched_line(
    cur: &Totals,
    unattributed: f64,
    split: &[ProviderSplit],
    window: i64,
) -> String {
    if cur.revenue_usd <= 0.0 || unattributed < 0.005 {
        return String::new();
    }
    let sum = |f: fn(&ProviderSplit) -> u64| split.iter().map(f).sum::<u64>();
    let (no_visitor, unseen) = (sum(|s| s.no_visitor), sum(|s| s.unseen));
    let mut why = Vec::new();
    if no_visitor > 0 {
        why.push(format!(
            "{} had no visitor ID",
            plural(no_visitor, "payment")
        ));
    }
    if unseen > 0 {
        why.push(format!(
            "{} had no visit in the {window} days before paying",
            plural(unseen, "payment")
        ));
    }
    let pct = ((cur.revenue_usd - unattributed) / cur.revenue_usd * 100.0).floor();
    let head = format!("{pct:.0}% of revenue is matched to a visit.");
    if why.is_empty() {
        return head;
    }
    format!("{head} {}.", why.join(", "))
}
