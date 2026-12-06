//! Serves the seeded app and writes its pages to static HTML.

use super::*;

/// Seeds a throwaway data dir, serves the app on localhost and writes the reachable demo pages to `out`.
pub async fn export(out: &Path) -> anyhow::Result<()> {
    let dir = std::env::temp_dir().join(format!("virling-demo-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir)?;
    let result = run(&dir, out).await;
    std::fs::remove_dir_all(&dir).ok();
    result
}

/// Seeds `dir` as a data directory owned by `email`, for running the app on the sample data.
pub async fn data(dir: &Path, email: &str) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let (state, _) = seeded(dir, email).await?;
    state.db.close().await;
    Ok(())
}

/// The demo account, site and sample data in `dir`, plus a session token for `email`.
pub(super) async fn seeded(dir: &Path, email: &str) -> anyhow::Result<(AppState, String)> {
    let db = crate::open_sqlite(dir).await?;
    let account = sites::find_or_create_account(&db, email).await?;
    let site = sites::create_site(&db, &account, DOMAIN, "UTC").await?;
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "INSERT INTO site_icons (site_id, content_type, body, fetched_at, title) VALUES (?, 'image/svg+xml', ?, ?, 'Tallybird | Invoicing for freelancers')",
    )
    .bind(&site)
    .bind(SITE_ICON.as_bytes())
    .bind(now.unix_timestamp())
    .execute(&db)
    .await?;
    sqlx::query(
        "INSERT INTO funnels (id, site_id, name, steps, created_at) VALUES ('funnel0', ?, 'Trial path', ?, ?)",
    )
    .bind(&site)
    .bind("page:/pricing\ngoal:signup\ngoal:trial")
    .bind(now.unix_timestamp())
    .execute(&db)
    .await?;
    sqlx::query(
        "INSERT INTO launches (site_id, name, channel, day, created_at) VALUES (?, 'New pricing page', '', ?, ?)",
    )
    .bind(&site)
    .bind((now.date() - Duration::days(3)).to_string())
    .bind(now.unix_timestamp())
    .execute(&db)
    .await?;
    crate::spend::save(&db, &site, "Paid 300\nFees 2.9% + 0.30").await?;
    sqlx::query("INSERT INTO report_brands (site_id, agency_name) VALUES (?, ?)")
        .bind(&site)
        .bind("Fieldwork Studio")
        .execute(&db)
        .await?;
    sqlx::query("UPDATE accounts SET account_type = 'agency' WHERE id = ?")
        .bind(&account)
        .execute(&db)
        .await?;
    let token = auth::random_token();
    sqlx::query(
        "INSERT INTO sessions (token_hash, account_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
    )
    .bind(auth::hash_token(&token))
    .bind(&account)
    .bind(now.unix_timestamp())
    .bind(now.unix_timestamp() + 3600)
    .execute(&db)
    .await?;
    fetch_favicons(&db).await?;

    let store = Arc::new(DuckStore::open(&dir.join("events.duckdb"))?);
    let (events, payments, subscriptions) = seed(&site, now);
    store.insert_events(&events)?;
    store.upsert_payments(&payments)?;
    store.insert_reads(&reads(&events, &payments))?;
    let cards: Arc<dyn EventStore> = store.clone();
    crate::speed::refresh(&db, &cards).await?;
    store.replace_subscriptions(&site, "stripe", &subscriptions)?;
    for (n, (slug, name, source, channel, path)) in LINKS.iter().enumerate() {
        let clicks: HashSet<&str> = events
            .iter()
            .filter(|e| e.utm_campaign.as_deref() == Some(*slug) && e.ts > now - Duration::days(30))
            .map(|e| e.session_id.as_str())
            .collect();
        sqlx::query(
            "INSERT INTO short_links (id, site_id, slug, name, destination, source, channel, clicks, last_click_at, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(format!("link{n}"))
        .bind(&site)
        .bind(slug)
        .bind(name)
        .bind(format!("https://{DOMAIN}{path}"))
        .bind(source)
        .bind(channel)
        .bind(clicks.len() as i64 * 23 / 20)
        .bind(now.unix_timestamp())
        .bind((now - Duration::days(DAYS - 10 * n as i64)).unix_timestamp())
        .execute(&db)
        .await?;
    }
    let mut tx = db.begin().await?;
    let mut pages: HashMap<(&str, &str), (i64, i64)> = HashMap::new();
    for d in 0..DAYS {
        for (i, (bot, per_day)) in CRAWLS.iter().enumerate() {
            let n = (per_day * (1 + (d as usize * 7 + i * 3) % 5) / 3) as i64;
            let seen =
                (now - Duration::days(d) - Duration::hours(1 + i as i64 * 5 % 23)).unix_timestamp();
            sqlx::query("INSERT INTO crawler_days (site_id, day, bot, hits, last_seen) VALUES (?, ?, ?, ?, ?)")
                .bind(&site)
                .bind(seen.div_euclid(86400))
                .bind(bot)
                .bind(n)
                .bind(seen)
                .execute(&mut *tx)
                .await?;
            for j in 0..n.min(4) {
                let page = pages
                    .entry((
                        bot,
                        CRAWLED[(d as usize + i * 5 + j as usize * 3) % CRAWLED.len()],
                    ))
                    .or_insert((0, seen));
                page.0 += (n / (j + 1)).max(1);
                page.1 = page.1.max(seen);
            }
        }
    }
    for ((bot, path), (hits, seen)) in pages {
        sqlx::query("INSERT INTO crawler_pages (site_id, bot, path, hits, last_seen) VALUES (?, ?, ?, ?, ?)")
            .bind(&site)
            .bind(bot)
            .bind(path)
            .bind(hits)
            .bind(seen)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    let vault = crypto::Vault::load(dir, None)?;
    seed_answers(&db, &site, now, &vault).await?;
    let config = Config {
        marketing: false,
        app: true,
        trust_proxy: false,
        events_per_second: 200,
        base_url: "https://go.tallybird.app".into(),
        mcp_url: None,
        waitlist_from: String::new(),
        hosted: false,
        ai_keys: Default::default(),
        ai_budget_usd: None,
        turnstile: None,
        billing: None,
        self_track_site: None,
        appsumo: None,
    };
    let state = AppState::new(config, db.clone(), store, mail::Mailer::Log, vault);
    sync::rebuild_attribution(&state, Some(&site)).await;
    Ok((state, token))
}

/// Reading time and scroll for a third of the pageviews, a little deeper for visitors who paid.
fn reads(events: &[Event], payments: &[Payment]) -> Vec<Read> {
    let paid: HashSet<&str> = payments
        .iter()
        .filter_map(|p| p.visitor_id.as_deref())
        .collect();
    events
        .iter()
        .filter(|e| e.kind == "pageview")
        .enumerate()
        .filter(|(i, _)| i % 3 == 0)
        .map(|(i, e)| {
            let n = (i * 7919 + e.path.len() * 31) % 100;
            let bonus = paid.contains(e.visitor_id.as_str()) as usize;
            let page = e.path.bytes().map(usize::from).sum::<usize>();
            Read {
                site_id: e.site_id.clone(),
                ts: e.ts,
                visitor_id: e.visitor_id.clone(),
                path: e.path.clone(),
                secs: (10 + n * 2 + bonus * 50) as u16,
                scroll: (20 + n * 6 / 10 + bonus * 20).min(100) as u8,
                // Each page its own speed, with slow loads more common for visitors who did not pay.
                vitals: Some([
                    (1100 + page % 9 * 300 + n * 12 + (1 - bonus) * usize::from(n % 4 == 0) * 1800)
                        as u32,
                    if n % 3 == 0 {
                        110 + n * 3 + page % 4 * 60
                    } else {
                        0
                    } as u32,
                    (n % 5 * 20 + usize::from(page % 5 == 0) * 220) as u32,
                ]),
            }
        })
        .collect()
}

async fn run(dir: &Path, out: &Path) -> anyhow::Result<()> {
    let (state, token) = seeded(dir, "maya.chen@tallybird.app").await?;
    let db = state.db.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    tokio::spawn(axum::serve(listener, app::router(state)).into_future());

    let client = reqwest::Client::new();
    let cookie = format!("{}={token}", auth::SESSION_COOKIE);
    let fetch = async |url: &str, drawer: bool| -> anyhow::Result<String> {
        let mut req = client.get(format!("{base}{url}")).header("cookie", &cookie);
        if drawer {
            req = req.header("x-drawer", "1");
        }
        let res = req.send().await?.error_for_status()?;
        anyhow::ensure!(res.url().path().starts_with("/app/"), "{url} redirected");
        Ok(res.text().await?)
    };
    let mut queue: VecDeque<String> = ["", "/payments", "/visitors", "/retention", "/report"]
        .iter()
        .map(|p| format!("/app/{DOMAIN}{p}"))
        .collect();
    let mut seen: HashSet<String> = queue.iter().filter_map(|u| target(u)).collect();
    let mut timelines = 0;
    let mut pages = Vec::new();
    while let Some(url) = queue.pop_front() {
        let page = fetch(&url, false)
            .await
            .with_context(|| format!("fetching {url}"))?;
        for link in links(&page) {
            let Some(t) = target(&link) else { continue };
            let timeline = is_timeline(&t);
            if (!timeline || timelines < TIMELINES) && seen.insert(t) {
                timelines += usize::from(timeline);
                queue.push_back(link);
            }
        }
        let path = target(&url).expect("queued urls have a target");
        if path.starts_with("/demo/answers/")
            || path.starts_with("/demo/payments/") && path.matches('/').count() == 5
        {
            pages.push((path.clone(), "drawer.html", fetch(&url, true).await?));
        }
        pages.push((path, "index.html", page));
    }

    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }
    let mut rewritten = Vec::new();
    let mut hosts = HashSet::new();
    for (path, file, html) in &pages {
        let html = seo_tags(&rewrite(html, &seen), path, file);
        if let Some(i) = html
            .find("class=\"letter\"")
            .or_else(|| html.find("<span class=\"favicon\">"))
            .or_else(|| html.find("<span class=\"favicon sm\">"))
        {
            anyhow::bail!(
                "{path}{file} shows a letter tile: {}",
                &html[i.saturating_sub(300)..i]
            );
        }
        hosts.extend(source_icons(&html));
        rewritten.push((path, file, html));
    }
    let icon_dir = out.join("icons");
    std::fs::create_dir_all(&icon_dir)?;
    std::fs::write(icon_dir.join("site.svg"), SITE_ICON)?;
    for (slug, svg) in icons::UA_ICONS {
        std::fs::write(icon_dir.join(format!("{slug}.svg")), svg)?;
    }
    let mut kinds = HashMap::new();
    for host in &hosts {
        let (kind, body) = favicon::source_body(&db, host)
            .await
            .with_context(|| format!("no cached icon for {host}"))?;
        std::fs::write(icon_dir.join(icon_file(host, &kind)), body)?;
        kinds.insert(host.clone(), kind);
    }
    for (path, file, html) in &rewritten {
        write(out, path, file, &local_icons(html, &kinds))?;
    }
    std::fs::write(out.join("app.css"), include_str!("../../assets/app.css"))?;
    std::fs::write(out.join("app.js"), include_str!("../../assets/app.js"))?;
    std::fs::write(out.join("globe.js"), include_str!("../../assets/globe.js"))?;
    std::fs::create_dir_all(out.join("vendor"))?;
    std::fs::write(
        out.join("vendor/three-r170.module.min.js"),
        include_str!("../../assets/vendor/three-r170.module.min.js"),
    )?;
    std::fs::create_dir_all(out.join("globe"))?;
    std::fs::write(
        out.join("globe/countries.json"),
        include_str!("../../assets/globe/countries.json"),
    )?;
    let flag_dir = out.join("flags");
    std::fs::create_dir_all(&flag_dir)?;
    for (code, _) in COUNTRIES {
        let (_, svg) = flags::lookup(code).context("flag")?;
        std::fs::write(
            flag_dir.join(format!("{}.svg", code.to_ascii_lowercase())),
            svg,
        )?;
    }
    println!(
        "Wrote {} pages and {} favicons to {}",
        pages.len(),
        hosts.len(),
        out.display()
    );
    Ok(())
}
