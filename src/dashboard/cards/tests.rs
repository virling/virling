use super::*;

fn row(key: &str, visitors: u64, revenue: f64) -> BreakdownRow {
    BreakdownRow {
        key: Some(key.into()),
        label: key.into(),
        unattributed: false,
        visitors,
        payments: 1,
        customers: 1,
        refunded: 0,
        revenue_usd: revenue,
        revenue_per_visitor: Some(revenue / visitors as f64),
        avg_visit_secs: None,
    }
}

#[test]
fn refund_rate_is_a_dash_without_refunds() {
    let mut r = row("Social", 10, 50.0);
    assert_eq!(refund_rate(&r), "–");
    r.payments = 8;
    r.refunded = 1;
    assert_eq!(refund_rate(&r), "12.5%");
    r.payments = 0;
    assert_eq!(refund_rate(&r), "–");
}

#[test]
fn languages_read_as_names_with_flags() {
    assert_eq!(language_name("en-US"), "English (US)");
    assert_eq!(language_name("en-GB"), "English (UK)");
    assert_eq!(language_name("de-AT"), "German (Austria)");
    assert_eq!(language_name("de"), "German");
    assert_eq!(language_name("xx-YY"), "xx-YY");
    let us = item(Tab::Language, &row("en-US", 10, 5.0));
    assert!(us.icon.contains("/assets/flags/us.svg"));
    assert_eq!(
        (us.sub.as_str(), us.filter[0].1.as_str()),
        ("en-US", "en-US")
    );
    assert!(
        item(Tab::Language, &row("de", 10, 5.0))
            .icon
            .contains("M4 5h9")
    );
}

fn base() -> Base {
    Base {
        visitors: 400,
        revenue: 400.0,
        avg: Some(1.0),
        warn_small: true,
        hide: false,
    }
}

fn href(f: &[(&'static str, String)]) -> String {
    f.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&")
}

#[test]
fn bars_scale_to_site_shares_and_badge_against_the_average() {
    let q = HashMap::new();
    let picks = picks(&q);
    let rows = [row("Social", 100, 300.0), row("AI", 300, 100.0)];
    let kids = [
        row("AI|chatgpt.com", 200, 80.0),
        row("AI|claude.ai", 100, 20.0),
    ];
    let data = vec![(rows.to_vec(), kids.to_vec()); 4];
    let c = card(&picks[0], &data, &base(), "/app/x.com", &[], &href);
    let r = &c.panels[0].rows;
    assert_eq!(r[0].name, "Social", "most revenue first");
    assert_eq!((r[0].ratio.as_str(), r[0].tone), ("3.0x", "up"));
    assert_eq!((r[1].ratio.as_str(), r[1].tone), ("0.3x", "down"));
    assert_eq!(r[1].href, "channel=AI");
    assert_eq!(r[1].sub, "ChatGPT, Claude");
    assert_eq!(r[1].kids[0].href, "source=chatgpt.com");
    assert!(c.panels[0].openable && r[0].kids.is_empty());
    assert!(c.panels[0].on && !c.panels[1].on);
}

#[test]
fn ai_to_cash_joins_crawls_answers_visits_and_revenue() {
    let sources = [row("AI|chatgpt.com", 15, 80.0)];
    let now = OffsetDateTime::from_unix_timestamp(3600).unwrap();
    let mut ai = ai_card(&sources, &[], &[], &base(), &[], None, &href, now);
    assert!(ai_cash(&ai).iter().all(|r| r.named == "\u{2013}"));
    let answer = |company: &'static str, mentioned: &str| crate::dashboard::answers::AnswerRow {
        icon: String::new(),
        name: "x",
        company,
        sub: String::new(),
        href: String::new(),
        reads: "0".into(),
        reads_title: String::new(),
        mentioned: mentioned.into(),
        was: String::new(),
        tone: "",
        visitors: "0".into(),
        revenue: "$0".into(),
    };
    ai.answers = Some(crate::dashboard::answers::AnswersTab {
        rows: vec![
            answer("OpenAI", "7 of 20"),
            answer("Google", "3 of 20"),
            answer("Anthropic", "\u{2013}"),
        ],
        foot: "",
        link: "",
        note: "",
        failed: String::new(),
        settings: String::new(),
    });
    let rows = ai_cash(&ai);
    let seen: Vec<_> = rows
        .iter()
        .map(|r| (r.name.as_str(), r.named.as_str(), r.visitors.as_str()))
        .collect();
    assert_eq!(
        seen,
        [("OpenAI", "7 of 20", "15"), ("Google", "3 of 20", "0")]
    );
}

#[test]
fn ai_card_has_one_row_per_company() {
    let sources = [
        row("AI|chatgpt.com", 10, 50.0),
        row("AI|chat.openai.com", 5, 0.0),
        row("AI|claude.ai", 3, 30.0),
    ];
    let hit = |bot: &str, hits| BotHits {
        bot: bot.into(),
        hits,
        pages: 1,
        top_page: "/".into(),
        last_seen: 0,
    };
    let bots = [
        hit("GPTBot", 100),
        hit("OAI-SearchBot", 20),
        hit("ClaudeBot", 20),
        hit("PerplexityBot", 7),
    ];
    let channels = [row("AI", 18, 80.0)];
    let now = OffsetDateTime::from_unix_timestamp(3600).unwrap();
    let c = ai_card(&sources, &channels, &bots, &base(), &[], None, &href, now);
    let names: Vec<_> = c.rows.iter().map(|r| r.bar.name.as_str()).collect();
    assert_eq!(names, ["OpenAI", "Anthropic", "Perplexity"]);
    let openai = &c.rows[0];
    assert_eq!(
        (openai.bar.visitors.as_str(), openai.pages.as_str()),
        ("15", "120")
    );
    assert_eq!(openai.bar.sub, "chatgpt.com, chat.openai.com");
    assert_eq!(openai.bar.href, "source=chatgpt.com");
    let perplexity = &c.rows[2];
    assert_eq!(
        (
            perplexity.bar.visitors.as_str(),
            perplexity.bar.revenue.as_str(),
            perplexity.bar.per_visitor.as_str(),
            perplexity.pages.as_str(),
        ),
        ("0", "$0", "–", "7")
    );
    assert!(perplexity.bar.href.is_empty() && perplexity.bar.sub == "PerplexityBot");
    assert!(
        c.rows.iter().all(|r| r.bar.icon.contains("<svg")),
        "real logos"
    );
    assert!(
        perplexity
            .pages_title
            .starts_with("PerplexityBot (Search): 7 hits on 1 page, most read /")
    );
    let empty = ai_card(&[], &[], &[], &base(), &[], None, &href, now);
    assert!(empty.rows.is_empty() && empty.logos.len() == 5);
}

#[test]
fn direct_opens_into_how_visitors_arrived() {
    let picks = picks(&HashMap::new());
    let rows = vec![row("Direct", 30, 90.0), row("Social", 10, 0.0)];
    let kids = vec![
        row("Direct|Typed or bookmark", 18, 60.0),
        row("Direct|Shared link", 8, 30.0),
        row("Direct|Reddit app", 4, 0.0),
        row("Social|x.com", 10, 0.0),
    ];
    let data = vec![(rows, kids); 4];
    let c = card(&picks[0], &data, &base(), "/x", &[], &href);
    let direct = &c.panels[0].rows[0];
    let names: Vec<_> = direct.kids.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(names, ["Typed or bookmark", "Shared link", "Reddit app"]);
    assert_eq!(direct.kids[1].href, "direct=Shared link");
    assert!(c.panels[0].openable);
}

#[test]
fn hidden_amounts_show_shares_and_ratios() {
    let picks = picks(&HashMap::new());
    let data = vec![(vec![row("Social", 100, 300.0)], Vec::new()); 4];
    let hidden = Base {
        hide: true,
        ..base()
    };
    let r = &card(&picks[0], &data, &hidden, "/x", &[], &href).panels[0].rows[0];
    assert_eq!(
        (r.revenue.as_str(), r.per_visitor.as_str(), r.ratio.as_str()),
        ("75%", "3.0x", "")
    );
}

#[test]
fn tabs_keep_the_other_cards_and_jump_back_to_the_card() {
    let q: HashMap<String, String> = [("pages".to_string(), "before".to_string())].into();
    let picks = picks(&q);
    assert_eq!(picks[1].tab, 1);
    let params = params(&picks);
    assert_eq!(params, [("pages", "before")]);
    let c = card(&picks[0], &[], &base(), "/app/x.com", &params, &href);
    assert_eq!(
        c.tabs[1].href,
        "/app/x.com?pages=before&channels=source#channels"
    );
    assert_eq!(c.tabs[0].href, "/app/x.com?pages=before#channels");
    assert!(c.panels.is_empty());
}

#[test]
fn location_tabs_explain_missing_headers_once_visits_exist() {
    let picks = picks(&HashMap::new());
    let loc = picks.iter().find(|p| p.spec.key == "location").unwrap();
    let data = vec![(Vec::new(), Vec::new()); 3];
    let c = card(loc, &data, &base(), "/x", &[], &href);
    assert_eq!(c.panels[1].empty.0, "No cities for these visits");
    assert_eq!(c.panels[2].empty.0, "No locations yet");
    let none = Base {
        visitors: 0,
        ..base()
    };
    let c = card(loc, &data, &none, "/x", &[], &href);
    assert_eq!(c.panels[1].empty.0, "No locations yet");
}

#[test]
fn the_best_time_is_the_three_busiest_hours() {
    let rows = [
        row("1|09", 5, 0.0),
        row("2|09", 4, 0.0),
        row("3|14", 7, 0.0),
        row("3|15", 2, 0.0),
        row("4|20", 3, 0.0),
        row("5|03", 1, 0.0),
    ];
    assert_eq!(
        best_hours(&rows),
        "Best time to post: 09:00, 14:00 and 20:00"
    );
    assert_eq!(best_hours(&[]), "");
    let (visitors, _) = cells_of(&rows);
    assert_eq!((visitors[0][9], visitors[2][14]), (5, 7));
}
