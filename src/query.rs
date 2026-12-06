use anyhow::{Context, bail};
use clap::{Args, Subcommand};
use serde_json::Value;

use crate::dashboard::{group, native, plural, usd};

mod tables;

use tables::{
    breakdown_table, overview_table, payments_table, retention_table, sites_table, visitor_table,
};

pub const ABOUT: &str = "Read revenue analytics from a Virling server";

pub const LONG_ABOUT: &str = "Read revenue analytics from a Virling server through its read API.

Every command calls GET /api/v1 on the server at --url with the API key from --key.
Create a key in the app under Account settings > API keys. Keys are read-only.

Prints tables for people by default. Add --json to print the API response as JSON,
which is what scripts and AI agents should read.

Revenue is net of refunds, in USD. A payment is credited to one visit by the site's
attribution model; payments with no credited visit show as Unattributed.";

pub const EXAMPLES: &str = "Examples:
  export VIRLING_URL=https://stats.example.com VIRLING_API_KEY=vk_...
  virling query sites
  virling query overview --site example.com --range 30d
  virling query channels --from 2026-09-01 --to 2026-09-30
  virling query referrers --json
  virling query payments --limit 20 --filter attributed
  virling query retention --by referrer --range 90d
  virling query visitor vlx3k2a9b7f1c0d4e8

Run `virling query <COMMAND> --help` for each command's options.";

#[derive(Args)]
pub struct QueryArgs {
    /// Virling server URL
    #[arg(
        long,
        env = "VIRLING_URL",
        default_value = "http://localhost:8080",
        global = true,
        display_order = 100
    )]
    url: String,
    /// API key from Account settings > API keys
    #[arg(
        long,
        env = "VIRLING_API_KEY",
        hide_env_values = true,
        global = true,
        display_order = 101
    )]
    key: Option<String>,
    /// Site domain, such as example.com. Optional when the account has one site.
    #[arg(long, env = "VIRLING_SITE", global = true, display_order = 102)]
    site: Option<String>,
    /// Print the API response as JSON instead of a table
    #[arg(long, global = true, display_order = 103)]
    json: bool,
    #[command(subcommand)]
    command: QueryCommand,
}

#[derive(Args, Clone, Default)]
struct RangeArgs {
    /// Preset range ending today in the site's timezone. Default: 30d, or all for a site tracked 30 days or less.
    #[arg(long, value_parser = ["today", "7d", "30d", "90d", "12m", "all"], conflicts_with_all = ["from", "to"])]
    range: Option<String>,
    /// First local date, YYYY-MM-DD; needs --to
    #[arg(long, requires = "to")]
    from: Option<String>,
    /// Last local date, YYYY-MM-DD, inclusive; needs --from
    #[arg(long, requires = "from")]
    to: Option<String>,
}

#[derive(Args, Clone)]
struct BreakdownArgs {
    #[command(flatten)]
    range: RangeArgs,
    /// Rows to show, most revenue first
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

/// A breakdown command's after-help: what the columns mean, then examples.
macro_rules! breakdown_help {
    ($examples:literal) => {
        concat!(
            "Columns: visitors (visits that started in the range), payments and revenue\n",
            "credited to the row, and revenue per visitor. Sorted by revenue, then visitors.\n",
            "The Unattributed row holds payments with no credited visit.\n\nExamples:\n",
            $examples
        )
    };
}

#[derive(Subcommand)]
enum QueryCommand {
    /// List the sites this key can read
    #[command(after_help = "Examples:\n  virling query sites\n  virling query sites --json")]
    Sites,
    /// Visitors, revenue, conversion and revenue per visitor, with change vs the previous period
    #[command(
        long_about = "Visitors, revenue, payments, conversion and revenue per visitor for the range,
next to the period of the same length just before it, and the change between them.

Conversion is paying customers matched to a tracked visitor divided by visitors.
Revenue per visitor is matched revenue divided by visitors.",
        after_help = "Examples:\n  virling query overview --site example.com\n  virling query overview --range 7d\n  virling query overview --from 2026-09-01 --to 2026-09-30 --json"
    )]
    Overview(RangeArgs),
    /// Revenue by channel: Search, Communities, Social, AI, Email, Paid, Referral, Direct
    #[command(
        after_help = breakdown_help!("  virling query channels\n  virling query channels --range 90d --json")
    )]
    Channels(BreakdownArgs),
    /// Revenue by referring domain, such as chatgpt.com or news.ycombinator.com
    #[command(
        after_help = breakdown_help!("  virling query referrers --limit 10\n  virling query referrers --from 2026-09-01 --to 2026-09-30")
    )]
    Referrers(BreakdownArgs),
    /// Revenue by utm_campaign
    #[command(
        after_help = breakdown_help!("  virling query campaigns --range 30d")
    )]
    Campaigns(BreakdownArgs),
    /// Revenue by the first page of each visit
    #[command(
        after_help = breakdown_help!("  virling query landing-pages --limit 10")
    )]
    LandingPages(BreakdownArgs),
    /// Revenue by every page viewed; a payment counts for each page of its credited visit
    #[command(
        after_help = breakdown_help!("  virling query pages --limit 10")
    )]
    Pages(BreakdownArgs),
    /// Revenue by visitor country (two-letter code)
    #[command(
        after_help = breakdown_help!("  virling query countries")
    )]
    Countries(BreakdownArgs),
    /// Revenue by device: Desktop, Mobile, Tablet
    #[command(
        after_help = breakdown_help!("  virling query devices")
    )]
    Devices(BreakdownArgs),
    /// Revenue by any dimension, including keyword, browser and os
    #[command(
        after_help = breakdown_help!("  virling query breakdown keyword\n  virling query breakdown browser --json")
    )]
    Breakdown {
        #[arg(value_parser = crate::api::DIMENSIONS.map(|d| d.0))]
        dimension: String,
        #[command(flatten)]
        args: BreakdownArgs,
    },
    /// Which channels bring customers who keep paying: LTV, refunds and churn by first channel
    #[command(
        long_about = "Customers whose first payment falls in the range, grouped by the channel,
referrer or campaign credited for that first payment. Renewals keep the first channel.

Still paying: a live subscription per the provider, else a payment not fully refunded
within the last billing interval plus 7 days. Net LTV is every payment so far, net of
refunds. Refund rate is the share of customers with any refund. 30-day churn looks at
customers who first paid 30 to 60 days ago, whatever the range: the share with no
payment and no live subscription in the last 30 days.",
        after_help = "Examples:\n  virling query retention\n  virling query retention --by referrer --range 90d\n  virling query retention --by campaign --json"
    )]
    Retention {
        #[command(flatten)]
        range: RangeArgs,
        /// Group customers by their first payment's channel, referrer or campaign
        #[arg(long, default_value = "channel", value_parser = ["channel", "referrer", "campaign"])]
        by: String,
        /// Rows to show, most customers first
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Payments, newest first, with the visit credited for each
    #[command(
        long_about = "Payments in the range, newest first, with the source and campaign of the visit
credited for each, and the visitor ID to pass to `virling query visitor`.",
        after_help = "Examples:\n  virling query payments --limit 20\n  virling query payments --filter unattributed --range 90d\n  virling query payments --limit 50 --offset 50 --json"
    )]
    Payments {
        #[command(flatten)]
        range: RangeArgs,
        /// Which payments to list
        #[arg(long, default_value = "all", value_parser = ["all", "attributed", "unattributed", "refunded"])]
        filter: String,
        /// Payments per page, up to 200
        #[arg(long, default_value_t = 20)]
        limit: u32,
        /// Payments to skip, for the next page
        #[arg(long, default_value_t = 0)]
        offset: u32,
    },
    /// Everything one visitor did: visits, pages, goals, exits and payments
    #[command(
        long_about = "Every visit of one visitor, oldest first, with the pages they saw, goals they
completed, where they left and the payments they made. Find visitor IDs in the
Visitor column of `virling query payments`.",
        after_help = "Examples:\n  virling query visitor vlx3k2a9b7f1c0d4e8\n  virling query visitor vlx3k2a9b7f1c0d4e8 --json"
    )]
    Visitor {
        /// Visitor ID
        id: String,
    },
}

struct Client {
    http: reqwest::Client,
    base: url::Url,
    key: String,
}

impl Client {
    async fn get(&self, segments: &[&str], query: &[(&str, String)]) -> anyhow::Result<Value> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| anyhow::anyhow!("--url must be an http or https URL"))?
            .pop_if_empty()
            .extend(["api", "v1"])
            .extend(segments);
        let res = self
            .http
            .get(url.clone())
            .bearer_auth(&self.key)
            .query(query)
            .send()
            .await
            .with_context(|| format!("could not reach {}", self.base))?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = body["error"].as_str().unwrap_or("unexpected response");
            let hint = match status.as_u16() {
                401 => {
                    "\nCreate a key in Account settings > API keys and pass it with --key or VIRLING_API_KEY."
                }
                404 if body.is_null() => {
                    "\nThis server has no read API. Check --url, and that it runs with --app."
                }
                _ => "",
            };
            bail!("{status}: {msg}{hint}");
        }
        Ok(body)
    }

    /// The --site domain, or the account's only site.
    async fn site(&self, site: Option<String>) -> anyhow::Result<String> {
        if let Some(s) = site {
            return Ok(s);
        }
        let body = self.get(&["sites"], &[]).await?;
        let domains: Vec<&str> = body["sites"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["domain"].as_str())
            .collect();
        match domains[..] {
            [one] => Ok(one.to_string()),
            [] => bail!("this account has no sites"),
            _ => bail!("pass --site, one of: {}", domains.join(", ")),
        }
    }
}

fn range_query(r: &RangeArgs) -> Vec<(&'static str, String)> {
    let mut q = Vec::new();
    for (k, v) in [("range", &r.range), ("from", &r.from), ("to", &r.to)] {
        if let Some(v) = v {
            q.push((k, v.clone()));
        }
    }
    q
}

/// Runs a query command and returns what to print.
pub async fn run(args: QueryArgs) -> anyhow::Result<String> {
    let key = args.key.clone().filter(|k| !k.trim().is_empty()).context(
        "no API key: create one in Account settings > API keys, then pass --key or set VIRLING_API_KEY",
    )?;
    let base = url::Url::parse(args.url.trim()).context("--url is not a valid URL")?;
    let client = Client {
        http: reqwest::Client::builder()
            .user_agent(concat!("virling-cli/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(60))
            .build()?,
        base,
        key,
    };
    let (body, table): (Value, fn(&Value) -> String) = match args.command {
        QueryCommand::Sites => (client.get(&["sites"], &[]).await?, sites_table),
        QueryCommand::Overview(range) => {
            let site = client.site(args.site).await?;
            (
                client
                    .get(&["sites", &site, "overview"], &range_query(&range))
                    .await?,
                overview_table,
            )
        }
        QueryCommand::Payments {
            range,
            filter,
            limit,
            offset,
        } => {
            let site = client.site(args.site).await?;
            let mut q = range_query(&range);
            q.extend([
                ("filter", filter),
                ("limit", limit.to_string()),
                ("offset", offset.to_string()),
            ]);
            (
                client.get(&["sites", &site, "payments"], &q).await?,
                payments_table,
            )
        }
        QueryCommand::Retention { range, by, limit } => {
            let site = client.site(args.site).await?;
            let body = client
                .get(&["sites", &site, "retention"], &range_query(&range))
                .await?;
            return Ok(if args.json {
                serde_json::to_string_pretty(&body)? + "\n"
            } else {
                retention_table(&body, &by, limit)
            });
        }
        QueryCommand::Visitor { id } => {
            let site = client.site(args.site).await?;
            (
                client.get(&["sites", &site, "visitors", &id], &[]).await?,
                visitor_table,
            )
        }
        cmd => {
            let (dimension, b) = match cmd {
                QueryCommand::Channels(b) => ("channel".to_string(), b),
                QueryCommand::Referrers(b) => ("referrer".to_string(), b),
                QueryCommand::Campaigns(b) => ("campaign".to_string(), b),
                QueryCommand::LandingPages(b) => ("landing_page".to_string(), b),
                QueryCommand::Pages(b) => ("page".to_string(), b),
                QueryCommand::Countries(b) => ("country".to_string(), b),
                QueryCommand::Devices(b) => ("device".to_string(), b),
                QueryCommand::Breakdown { dimension, args } => (dimension, args),
                _ => unreachable!("handled above"),
            };
            let site = client.site(args.site).await?;
            let mut q = range_query(&b.range);
            q.push(("limit", b.limit.to_string()));
            (
                client
                    .get(&["sites", &site, "breakdown", &dimension], &q)
                    .await?,
                breakdown_table,
            )
        }
    };
    Ok(if args.json {
        serde_json::to_string_pretty(&body)? + "\n"
    } else {
        table(&body)
    })
}

#[cfg(test)]
mod tests;
