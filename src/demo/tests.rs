use super::*;

#[tokio::test]
async fn demo_totals_reconcile() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _) = seeded(dir.path(), "maya.chen@tallybird.app").await.unwrap();
    let site: String = sqlx::query_scalar("SELECT id FROM sites")
        .fetch_one(&state.db)
        .await
        .unwrap();
    let today = OffsetDateTime::now_utc().date();
    for days in [7, 30, 90] {
        let p = crate::stats::Period {
            from: today - Duration::days(days - 1),
            to: today,
            tz: "UTC".into(),
        };
        let r = state.events.report(&site, &p).unwrap();
        let split = state.events.payment_split(&site, &p).unwrap();
        let c = &r.overview.current;
        let un = r.channels.iter().find(|x| x.unattributed);
        let chan_v: u64 = r.channels.iter().map(|x| x.visitors).sum();
        let chan_rev: f64 = r.channels.iter().map(|x| x.revenue_usd).sum();
        let chan_pay: u64 = r.channels.iter().map(|x| x.payments).sum();
        let near = |a: f64, b: f64| (a - b).abs() < 0.01;
        assert!(
            near(chan_rev, c.revenue_usd),
            "{days}d channels add up to revenue"
        );
        assert_eq!(chan_pay, c.payments, "{days}d channels add up to payments");
        let (un_pay, un_rev) = un.map_or((0, 0.0), |u| (u.payments, u.revenue_usd));
        let no_visit: u64 = split.iter().map(|s| s.no_visitor + s.unseen).sum();
        assert_eq!(
            un_pay, no_visit,
            "{days}d unmatched payments are the Unattributed row"
        );
        assert!(un_rev <= c.revenue_usd && c.matched_revenue_usd <= c.revenue_usd - un_rev + 0.01);
        assert!(c.converted <= c.customers && c.customers <= c.payments);
        assert!(c.new_customers <= c.customers && c.matched_payments <= c.payments);
        let rpv = c.matched_revenue_usd / c.visitors as f64;
        assert!(
            c.revenue_per_visitor.is_some_and(|v| near(v, rpv)),
            "{days}d revenue per visitor"
        );
        assert!(chan_v >= c.visitors && r.channels.iter().all(|x| x.visitors <= c.visitors));
    }
}

#[test]
fn only_the_demo_home_can_be_indexed() {
    let page = "<html><head></head><body></body></html>";
    assert!(seo_tags(page, "/demo/", "index.html").contains("rel=\"canonical\""));
    assert!(seo_tags(page, "/demo/payments/", "index.html").contains("noindex"));
    assert!(seo_tags(page, "/demo/payments/stripe/pi_1/", "index.html").contains("noindex"));
    assert_eq!(
        seo_tags("<main></main>", "/demo/answers/x/", "drawer.html"),
        "<main></main>"
    );
}

#[test]
fn maps_prebuilt_pages_only() {
    let d = format!("/app/{DOMAIN}");
    assert_eq!(target(&d).as_deref(), Some("/demo/"));
    assert_eq!(
        target(&format!("{d}?sources=referrer&range=7d")).as_deref(),
        Some("/demo/7d-sources-referrer/")
    );
    assert_eq!(
        target(&format!("{d}/payments?filter=refunded")).as_deref(),
        Some("/demo/payments/refunded/")
    );
    assert_eq!(
        target(&format!("{d}/payments/stripe/pi_1")).as_deref(),
        Some("/demo/payments/stripe/pi_1/")
    );
    assert_eq!(
        target(&format!("{d}/visitors?range=90d&exit=link")).as_deref(),
        Some("/demo/visitors/90d-exit-link/")
    );
    assert_eq!(
        target(&format!("{d}/visitors?channel=Organic%20search")).as_deref(),
        Some("/demo/visitors/channel-organic-search/")
    );
    assert_eq!(
        target(&format!("{d}/visitors?channel=Organic+search")).as_deref(),
        Some("/demo/visitors/channel-organic-search/")
    );
    assert_eq!(
        target(&format!("{d}/visitors/v1a2b")).as_deref(),
        Some("/demo/visitors/v1a2b/")
    );
    for gone in [
        "?range=12m",
        "?sort_pages=visitors",
        "?sources=referrer&pages=last",
        "/settings",
        "/payments?page=2",
        "/visitors?range=7d&channel=AI",
        "/visitors?exit=link&paid=yes",
    ] {
        assert_eq!(target(&format!("{d}{gone}")), None, "{gone}");
    }
}

#[test]
fn rewrite_drops_server_actions() {
    let d = format!("/app/{DOMAIN}");
    let html = format!(
        r#"<main class="content"><a href="{d}/payments/stripe/pi_1" data-drawer>x</a><a href="{d}/settings">Settings</a><a class="num sort" href="{d}?sort_pages=visitors">V</a><form method="post" action="/logout"><button>Sign out</button></form><img src="/assets/flags/de.svg"><a class="j-visitor" href="{d}/visitors/v9">Visitor timeline</a><a class="tab" href="{d}?range=7d&#38;sources=referrer#sources">R</a><a href="{d}?metric=visitors" data-metric="visitors">Visitors</a><a href="{d}?sources=keyword" data-tab="sources-p3">Keyword</a>"#
    );
    let built = HashSet::from([
        "/demo/payments/stripe/pi_1/".to_string(),
        "/demo/7d-sources-referrer/".to_string(),
    ]);
    let got = rewrite(&html, &built);
    assert!(got.contains(r#"<a href="/demo/payments/stripe/pi_1/" data-drawer="/demo/payments/stripe/pi_1/drawer.html">"#));
    assert!(!got.contains("Settings") && !got.contains("Sign out"));
    assert!(got.contains(r#"<a class="num sort">V</a>"#));
    assert!(got.contains(r#"<a data-metric="visitors">Visitors</a>"#));
    assert!(got.contains(r#"<a data-tab="sources-p3">Keyword</a>"#));
    assert!(got.contains("/demo/flags/de.svg") && got.contains("Demo with sample data."));
    assert!(!got.contains("Visitor timeline"));
    assert!(got.contains(r#"<a class="tab" href="/demo/7d-sources-referrer/#sources">"#));
}
