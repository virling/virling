use std::net::SocketAddr;

use clap::Parser;

use super::*;
use crate::api::tests::fixture;
use crate::{Cli, Command};

/// Serves the fixture on a local port and returns its URL and key.
async fn server() -> (crate::api::tests::Fixture, String) {
    let f = fixture().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app =
        crate::app::router(f.state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (f, url)
}

async fn query(url: &str, key: &str, args: &[&str]) -> anyhow::Result<String> {
    let mut argv = vec!["virling", "query", "--url", url, "--key", key];
    argv.extend(args);
    match Cli::try_parse_from(argv)?.command {
        Some(Command::Query(q)) => run(q).await,
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn prints_tables_and_json() {
    let (f, url) = server().await;
    let out = query(&url, &f.key, &["sites"]).await.unwrap();
    assert_eq!(out, "Site         Timezone\nexample.com  UTC\n");

    let out = query(&url, &f.key, &["overview", "--range", "7d"])
        .await
        .unwrap();
    assert!(out.starts_with("example.com  "), "{out}");
    assert!(
        out.contains("Revenue              $49.00     $0.00       -\n"),
        "{out}"
    );
    assert!(
        out.contains("Conversion           50.00%         -       -\n"),
        "{out}"
    );

    let out = query(&url, &f.key, &["channels", "--site", "example.com"])
        .await
        .unwrap();
    assert!(
        out.ends_with("Channel  Visitors  Payments  Revenue  Per visitor\nAI              2         1   $49.00       $24.50\n"),
        "{out}"
    );
    let v: Value = serde_json::from_str(
        &query(&url, &f.key, &["breakdown", "browser", "--json"])
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(v["dimension"], "browser");
    assert_eq!(v["rows"][0]["key"], "Firefox");

    let out = query(&url, &f.key, &["payments", "--limit", "5"])
        .await
        .unwrap();
    assert!(
        out.contains("$49   $49.00  ChatGPT  launch    paid    v1\n"),
        "{out}"
    );
    assert!(out.ends_with("Payments 1-1 of 1.\n"), "{out}");

    let out = query(&url, &f.key, &["retention", "--by", "referrer"])
        .await
        .unwrap();
    assert!(
        out.contains("Referrer  Customers  Still paying  Net LTV  Avg LTV  Refund rate  30-day churn\nChatGPT           1             1   $49.00   $49.00        0.00%             -\n"),
        "{out}"
    );
    assert!(out.ends_with("Only 1 day of payments so far. LTV needs about 60 days to mean much; refunds and churn count now.\n"), "{out}");
    let v: Value =
        serde_json::from_str(&query(&url, &f.key, &["retention", "--json"]).await.unwrap())
            .unwrap();
    assert_eq!(v["channels"][0]["customers"], 1);

    let out = query(&url, &f.key, &["visitor", "v1"]).await.unwrap();
    assert!(
        out.contains("Visit from ChatGPT (AI), campaign launch, 2 pages\n"),
        "{out}"
    );
    assert!(out.contains("  page     / (1m 0s)\n"), "{out}");
    assert!(out.contains("payment  $49 (stripe, paid)\n"), "{out}");
    assert!(out.ends_with("Paid $49.00 in 1 payment.\n"), "{out}");
}

#[tokio::test]
async fn explains_failures() {
    let (f, url) = server().await;
    let err = query(&url, "vk_wrong", &["sites"]).await.unwrap_err();
    assert!(
        err.to_string().contains("Account settings > API keys"),
        "{err}"
    );
    let err = query(&url, &f.key, &["overview", "--site", "other.com"])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("site not found"), "{err}");
    let err = query(&url, &f.key, &["visitor", "nobody"])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("visitor not found"), "{err}");
    assert!(
        query(&url, &f.key, &["overview", "--from", "2026-01-01"])
            .await
            .is_err()
    );
    assert!(query(&url, &f.key, &["breakdown", "planet"]).await.is_err());
    let err = query(&url, " ", &["sites"]).await.unwrap_err();
    assert!(err.to_string().contains("no API key"), "{err}");
}

#[test]
fn every_command_has_examples() {
    use clap::CommandFactory;
    let cli = Cli::command();
    let query = cli.find_subcommand("query").unwrap();
    for sub in query.get_subcommands().filter(|s| s.get_name() != "help") {
        let help = sub
            .get_after_help()
            .map(|h| h.to_string())
            .unwrap_or_default();
        assert!(
            help.contains("virling query"),
            "{} has no examples",
            sub.get_name()
        );
    }
}
