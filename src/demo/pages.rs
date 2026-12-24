//! Favicons, links and rewrites for the exported pages.

use super::*;

/// Caches the favicon of every seeded host without a bundled logo, so no row falls back to a letter.
pub(super) async fn fetch_favicons(db: &sqlx::SqlitePool) -> anyhow::Result<()> {
    let client = favicon::client();
    let exits = EXITS.iter().filter_map(|e| e.split('/').next());
    for name in SOURCES.iter().filter_map(|s| s.host).chain(exits) {
        if icons::brand_slug(name).is_some() {
            continue;
        }
        let host = favicon::source_host(name).context("source host")?;
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
            favicon::save_source(db, &client, &host, format!("https://{host}/").parse()?).await;
            if favicon::source_icon(&host).is_some() {
                break;
            }
        }
        anyhow::ensure!(
            favicon::source_icon(&host).is_some(),
            "no favicon for {host}"
        );
    }
    Ok(())
}

pub(super) fn is_timeline(target: &str) -> bool {
    target.starts_with("/demo/visitors/v")
}

/// Hosts of the cached favicons a page shows.
pub(super) fn source_icons(html: &str) -> Vec<String> {
    html.split("src=\"/source-icons/")
        .skip(1)
        .filter_map(|s| s.split(['?', '"']).next())
        .map(str::to_string)
        .collect()
}

pub(super) fn icon_file(host: &str, kind: &str) -> String {
    let ext = match kind {
        "image/svg+xml" => "svg",
        "image/png" => "png",
        "image/webp" => "webp",
        _ => "ico",
    };
    format!("{host}.{ext}")
}

/// Points favicon and logo images at the files the export writes under /demo/icons.
pub(super) fn local_icons(html: &str, kinds: &HashMap<String, String>) -> String {
    let site = format!("src=\"/app/{DOMAIN}/icon");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((i, prefix, is_site)) = [("src=\"/source-icons/", false), (&*site, true)]
        .into_iter()
        .filter_map(|(p, is_site)| rest.find(p).map(|i| (i, p, is_site)))
        .min_by_key(|m| m.0)
    {
        out.push_str(&rest[..i]);
        let tail = &rest[i + prefix.len()..];
        let end = tail.find('"').unwrap_or(tail.len());
        let file = if is_site {
            "site.svg".to_string()
        } else {
            let host = tail[..end].split('?').next().unwrap_or_default();
            icon_file(host, kinds.get(host).map_or("", String::as_str))
        };
        out.push_str(&format!("src=\"/demo/icons/{file}"));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out.replace("/assets/icons/", "/demo/icons/")
}

pub(super) fn write(out: &Path, path: &str, file: &str, html: &str) -> anyhow::Result<()> {
    let dir = out.join(path.trim_start_matches("/demo/"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(file), html)?;
    Ok(())
}

/// App links in a page, unescaped.
pub(super) fn links(html: &str) -> Vec<String> {
    html.split("href=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .filter(|h| h.starts_with("/app/"))
        .map(|h| h.replace("&#38;", "&"))
        .collect()
}

/// Static path for an app URL the demo prebuilds, or None for pages it leaves out.
pub(super) fn target(url: &str) -> Option<String> {
    let url = url.split('#').next().unwrap_or_default();
    let rest = url.strip_prefix("/app/")?.strip_prefix(DOMAIN)?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let params: Vec<(&str, &str)> = query
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| kv.split_once('=').unwrap_or((kv, "")))
        .collect();
    let (page, keys): (&str, &[&str]) = match path {
        "" => (
            "",
            &["range", "sources", "location", "pages", "ai", "goals"],
        ),
        "/payments" => ("payments/", &["range", "filter"]),
        "/report" => ("report/", &[]),
        "/globe" => ("globe/", &["range"]),
        "/retention" => ("retention/", &["range", "by"]),
        "/visitors" => ("visitors/", &["range", "exit", "paid", "channel", "goal"]),
        p if p.starts_with("/visitors/") => {
            let id = &p["/visitors/".len()..];
            let ok =
                query.is_empty() && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric());
            return ok.then(|| format!("/demo/visitors/{id}/"));
        }
        p if p.starts_with("/answers/") => {
            let id = &p["/answers/".len()..];
            let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase());
            return ok.then(|| format!("/demo/answers/{id}/"));
        }
        p => {
            let id = p.strip_prefix("/payments/")?;
            let ok = query.is_empty()
                && id.split('/').count() == 2
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/');
            return ok.then(|| format!("/demo/payments/{id}/"));
        }
    };
    let ranges_ok = params
        .iter()
        .all(|(k, v)| *k != "range" || matches!(*v, "7d" | "90d"));
    if !ranges_ok || params.iter().any(|(k, _)| !keys.contains(k)) {
        return None;
    }
    let extra = params.iter().filter(|(k, _)| *k != "range").count();
    let unranged = |k: &str| matches!(k, "channel" | "goal");
    if extra > 1 || (params.len() > 1 && params.iter().any(|(k, _)| unranged(k))) {
        return None;
    }
    let slug: Vec<String> = keys
        .iter()
        .filter_map(|k| params.iter().find(|p| p.0 == *k))
        .map(|(k, v)| match *k {
            "range" | "filter" => v.to_string(),
            _ => format!(
                "{k}-{}",
                v.replace("%20", "-").replace('+', "-").to_ascii_lowercase()
            ),
        })
        .collect();
    Some(if slug.is_empty() {
        format!("/demo/{page}")
    } else {
        format!("/demo/{page}{}/", slug.join("-"))
    })
}

/// The demo's own page may be found in search; its generated pages (every filter, payment and visitor) may not, nor their links followed.
pub(super) fn seo_tags(html: &str, path: &str, file: &str) -> String {
    let tag = if path == "/demo/" && file == "index.html" {
        r#"<meta name="description" content="Click through a Virling dashboard filled with sample data: revenue by channel, single payments and the visits before them.">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Virling">
<meta property="og:title" content="Virling demo dashboard">
<meta property="og:description" content="Click through a Virling dashboard filled with sample data: revenue by channel, single payments and the visits before them.">
<meta property="og:url" content="https://virling.com/demo/">
<meta property="og:image" content="https://virling.com/assets/art/og-share.jpg">
<meta name="twitter:card" content="summary_large_image">
<link rel="canonical" href="https://virling.com/demo/">"#
    } else {
        r#"<meta name="robots" content="noindex,nofollow">
<meta name="description" content="A page of the Virling demo dashboard, filled with sample data.">"#
    };
    html.replacen("</head>", &format!("{tag}\n</head>"), 1)
}

/// Points app links at the static pages, drops what needs a server and adds the demo banner.
pub(super) fn rewrite(html: &str, built: &HashSet<String>) -> String {
    let html = html
        .replace(
            &format!(r#"<a href="/app/{DOMAIN}/account">Account settings</a>"#),
            r#"<a href="https://app.virling.com/login">Account settings</a>"#,
        )
        .replace(
            r#"<form method="post" action="/logout"><button type="submit">Sign out</button></form>"#,
            r#"<a href="https://app.virling.com/login">Sign out</a>"#,
        );
    let mut out = String::with_capacity(html.len());
    let mut rest = html.as_str();
    while let Some(i) = rest.find("<a ") {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find('>').map_or(rest.len(), |e| e + 1);
        let tag = &rest[..end];
        let href = tag
            .split_once("href=\"")
            .and_then(|(_, h)| h.split('"').next())
            .unwrap_or_default();
        if href == "/app" {
            out.push_str(&tag.replacen("href=\"/app\"", "href=\"/\"", 1));
        } else if !href.starts_with("/app/") {
            out.push_str(tag);
        } else if let Some(t) = target(&href.replace("&#38;", "&")).filter(|t| built.contains(t)) {
            let plain = href.replace("&#38;", "&");
            let frag = plain.find('#').map_or("", |i| &plain[i..]);
            let tag = tag.replacen(
                &format!("href=\"{href}\""),
                &format!("href=\"{t}{frag}\""),
                1,
            );
            out.push_str(&tag.replace(
                " data-drawer>",
                &format!(" data-drawer=\"{t}drawer.html\">"),
            ));
        } else if !["class=", "data-metric=", "data-tab="]
            .iter()
            .any(|a| tag.contains(a))
            || tag.contains("class=\"b")
            || tag.contains("class=\"add\"")
            || tag.contains("class=\"j-visitor\"")
            || href.contains("/setup")
            || href.contains("/settings")
        {
            rest = &rest[rest.find("</a>").map_or(rest.len(), |c| c + 4)..];
            continue;
        } else {
            out.push_str(&tag.replacen(&format!(" href=\"{href}\""), "", 1));
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    while let Some(i) = out.find("<form") {
        let end = out[i..].find("</form>").map_or(out.len(), |e| i + e + 7);
        out.replace_range(i..end, "");
    }
    let mut from = 0;
    while let Some(i) = out[from..]
        .find("<section class=\"set-sec\">")
        .map(|i| from + i)
    {
        let end = out[i..]
            .find("</section>")
            .map_or(out.len(), |e| i + e + 10);
        if out[i..end].contains("class=\"card") {
            from = end;
        } else {
            out.replace_range(i..end, "");
            from = i;
        }
    }
    let sep = r#"<span class="vf-sep">Referrers</span>"#;
    if let Some(i) = out.find(sep)
        && out[i + sep.len()..].trim_start().starts_with("</div>")
    {
        out.replace_range(i..i + sep.len(), "");
    }
    out.replace("/assets/flags/", "/demo/flags/")
        .replace("/assets/app.css", "/demo/app.css")
        .replace("/assets/app.js", "/demo/app.js")
        .replace("/assets/globe.js", "/demo/globe.js")
        .replace("/assets/globe/", "/demo/globe/")
        .replace("/assets/vendor/", "/demo/vendor/")
        .replacen(
            "<main class=\"content\">",
            &format!("<main class=\"content\">\n{BANNER}"),
            1,
        )
}
