use super::*;

#[test]
fn reads_rounded_coordinates_and_rejects_bad_ones() {
    let mut h = HeaderMap::new();
    assert_eq!(coords(&h), None);
    h.insert("cf-iplatitude", "19.07598".parse().unwrap());
    h.insert("cf-iplongitude", "72.87766".parse().unwrap());
    assert_eq!(coords(&h), Some((19.08, 72.88)));
    h.insert("cf-iplatitude", "91".parse().unwrap());
    assert_eq!(coords(&h), None);
}

#[test]
fn reads_region_and_city_from_proxy_headers() {
    let mut h = HeaderMap::new();
    assert_eq!(
        place(&h, &["cf-region", "x-vercel-ip-country-region"]),
        None
    );
    h.insert("x-vercel-ip-city", "S%C3%A3o%20Paulo".parse().unwrap());
    h.insert("cf-region", "Bavaria".parse().unwrap());
    assert_eq!(
        place(&h, &["cf-ipcity", "x-vercel-ip-city"]).as_deref(),
        Some("São Paulo")
    );
    assert_eq!(
        place(&h, &["cf-region", "x-vercel-ip-country-region"]).as_deref(),
        Some("Bavaria")
    );
}

#[test]
fn trusts_cloudflare_headers_only_from_cloudflare() {
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    assert!(via_cloudflare(ip("162.158.12.1"), false));
    assert!(via_cloudflare(ip("::ffff:104.16.0.9"), false));
    assert!(via_cloudflare(ip("2606:4700:10::1"), false));
    assert!(!via_cloudflare(ip("203.0.113.7"), false));
    assert!(!via_cloudflare(ip("127.0.0.1"), false));
    assert!(via_cloudflare(ip("127.0.0.1"), true));
    assert!(via_cloudflare(ip("172.17.0.1"), true));
    assert!(!via_cloudflare(ip("203.0.113.7"), true));
    let mut h = HeaderMap::new();
    h.insert("cf-ipcountry", "de".parse().unwrap());
    h.insert("cf-connecting-ip", "198.51.100.4".parse().unwrap());
    h.insert("x-forwarded-for", "192.0.2.1".parse().unwrap());
    let peer = SocketAddr::from(([127, 0, 0, 1], 9));
    assert_eq!(country(&h, 0).as_deref(), Some("DE"));
    assert_eq!(country(&h, 1), None);
    assert_eq!(client_ip(&h, peer, true, true), ip("198.51.100.4"));
    assert_eq!(client_ip(&h, peer, true, false), ip("192.0.2.1"));
    assert_eq!(client_ip(&h, peer, false, false), ip("127.0.0.1"));
}

#[test]
fn macs_have_desktop_screens() {
    let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
    let ipad = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
    let win = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
    assert!(impossible_mac(mac, Some(800), None));
    assert!(impossible_mac(mac, Some(800), Some(1.0)));
    assert!(!impossible_mac(mac, Some(960), Some(1.5)), "zoomed in");
    assert!(!impossible_mac(mac, Some(1440), None));
    assert!(!impossible_mac(mac, None, None));
    assert!(!impossible_mac(ipad, Some(820), Some(2.0)));
    assert!(!impossible_mac(ipad, Some(820), None));
    assert!(!impossible_mac(win, Some(800), None));
}

#[test]
fn ignored_addresses_and_ranges_match() {
    let ip = |s: &str| s.parse::<IpAddr>().unwrap();
    let list = "203.0.113.7 198.51.100.0/24 2001:db8::/32";
    assert!(ip_ignored(list, ip("203.0.113.7")));
    assert!(!ip_ignored(list, ip("203.0.113.8")));
    assert!(ip_ignored(list, ip("198.51.100.200")));
    assert!(!ip_ignored(list, ip("198.51.101.1")));
    assert!(ip_ignored(list, ip("2001:db8:1::1")));
    assert!(!ip_ignored(list, ip("2001:db9::1")));
    assert!(!ip_ignored("", ip("203.0.113.7")));
    assert!(valid_ignore("10.0.0.0/8") && valid_ignore("::1"));
    assert!(!valid_ignore("10.0.0.0/33") && !valid_ignore("nope"));
}

#[test]
fn time_zones_map_to_countries() {
    assert_eq!(zone_country("Europe/Berlin").as_deref(), Some("DE"));
    assert_eq!(zone_country("America/Sao_Paulo").as_deref(), Some("BR"));
    assert_eq!(zone_country("Asia/Kolkata").as_deref(), Some("IN"));
    assert_eq!(zone_country("Asia/Calcutta").as_deref(), Some("IN"));
    assert_eq!(zone_country("Europe/Kiev").as_deref(), Some("UA"));
    assert_eq!(zone_country("UTC"), None);
    assert_eq!(zone_country(""), None);
}

#[test]
fn reads_the_operating_system() {
    let cases = [
        (
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)",
            "iOS",
        ),
        ("Mozilla/5.0 (Linux; Android 14; Pixel 8)", "Android"),
        ("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "Windows"),
        ("Mozilla/5.0 (X11; CrOS x86_64 14541.0.0)", "ChromeOS"),
        ("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)", "macOS"),
        ("Mozilla/5.0 (X11; Linux x86_64)", "Linux"),
        ("curl/8", "Other"),
    ];
    for (ua, want) in cases {
        assert_eq!(os(ua), want, "{ua}");
    }
}

#[test]
fn normalizes_browser_languages() {
    let cases = [
        ("en-US", false, Some("en-US")),
        ("en-us", false, Some("en-US")),
        ("de", false, Some("de")),
        ("zh-Hans-CN", false, Some("zh-CN")),
        ("pt_BR", false, Some("pt-BR")),
        ("es-419", false, Some("es")),
        ("en-GB", true, Some("en")),
        ("", false, None),
        ("*", false, None),
        ("english", false, None),
    ];
    for (tag, base, want) in cases {
        assert_eq!(language(tag, base).as_deref(), want, "{tag}");
    }
}

#[test]
fn sessions_expire_after_idle() {
    let s = Sessions::default();
    let t = OffsetDateTime::now_utc();
    let a = Arrival::default();
    let (id, _) = s.session_for("site", "v1", t, &a);
    assert_eq!(
        id,
        s.session_for("site", "v1", t + Duration::minutes(29), &a).0
    );
    assert_ne!(
        id,
        s.session_for("site", "v1", t + Duration::minutes(60), &a).0
    );
}

#[test]
fn returns_follow_the_threshold() {
    let s = Sessions::default();
    let t = OffsetDateTime::now_utc();
    let m = Duration::minutes;
    let load = |page: &str| Arrival {
        outside: true,
        page: Some(page.into()),
        threshold: m(5),
        ..Default::default()
    };
    let (a, _) = s.session_for("site", "v1", t, &load("/"));
    s.active("site", "v1", t + m(1), true);
    assert_eq!(
        s.session_for("site", "v1", t + m(3), &load("/")),
        (a.clone(), true)
    );
    s.active("site", "v1", t + m(4), true);
    let reload = Arrival {
        reload: true,
        ..load("/")
    };
    assert_eq!(s.session_for("site", "v1", t + m(12), &reload).0, a);
    s.active("site", "v1", t + m(13), true);
    let checkout = Arrival {
        keep: true,
        ..load("/welcome")
    };
    assert_eq!(s.session_for("site", "v1", t + m(23), &checkout).0, a);
    s.active("site", "v1", t + m(24), true);
    let other_page = Arrival {
        back_forward: true,
        ..load("/pricing")
    };
    assert_eq!(
        s.session_for("site", "v1", t + m(31), &other_page),
        (a.clone(), false)
    );
    s.active("site", "v1", t + m(32), true);
    let (b, back) = s.session_for("site", "v1", t + m(38), &load("/"));
    assert!(b != a && !back, "back after 6 minutes away is a new visit");
}

#[test]
fn www_and_same_visit_domains_are_not_exits() {
    let exit = |url: &str| exit_link(url, "example.com", "app.example.net docs.example.org");
    assert_eq!(exit("https://example.com/pricing"), None);
    assert_eq!(exit("https://www.example.com/"), None);
    assert_eq!(exit("https://app.example.net/signup"), None);
    assert_eq!(exit("https://www.docs.example.org/a"), None);
    assert_eq!(
        exit("https://x.com/virling?a=1").as_deref(),
        Some("x.com/virling")
    );
    assert_eq!(
        exit("https://example.net/").as_deref(),
        Some("example.net/")
    );
}

#[test]
fn subdomains_belong_to_site() {
    assert!(host_belongs("www.example.com", "example.com"));
    assert!(host_belongs("app.example.com", "example.com"));
    assert!(!host_belongs("example.com.evil.io", "example.com"));
    assert!(!host_belongs("notexample.com", "example.com"));
}

#[test]
fn cookieless_ids_are_stable_within_a_day() {
    let salt = DailySalt::default();
    let ip: IpAddr = "203.0.113.7".parse().unwrap();
    assert_eq!(
        salt.visitor_id("s", ip, "ua"),
        salt.visitor_id("s", ip, "ua")
    );
    assert_ne!(
        salt.visitor_id("s", ip, "ua"),
        salt.visitor_id("s", ip, "other")
    );
}
