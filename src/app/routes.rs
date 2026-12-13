//! Every route of the server.

use super::*;

pub fn router(state: AppState) -> Router {
    let mut app = Router::new()
        .route("/v.js", get(tracker))
        .route(
            "/v-compat.js",
            get(|| {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../../assets/v-compat.js"),
                )
            }),
        )
        .route(
            "/api/event",
            post(ingest::collect)
                .get(ingest::command)
                .options(ingest::preflight),
        )
        .route("/api/crawl", post(crawlers::collect))
        .route("/health", get(|| async { "ok" }))
        .route(
            "/assets/site.css",
            get(|| asset("text/css", include_str!("../../assets/site.css"))),
        )
        .route(
            "/assets/site.js",
            get(|| asset("text/javascript", include_str!("../../assets/site.js"))),
        )
        .route(
            "/assets/tokens.css",
            get(|| asset("text/css", include_str!("../../assets/tokens.css"))),
        )
        .route(
            "/assets/home-top.css",
            get(|| asset("text/css", include_str!("../../assets/home-top.css"))),
        )
        .route(
            "/assets/home.css",
            get(|| asset("text/css", include_str!("../../assets/home.css"))),
        )
        .route(
            "/assets/grain.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../../assets/grain.png").as_slice(),
                )
            }),
        )
        .route(
            "/assets/grain-light.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../../assets/grain-light.png").as_slice(),
                )
            }),
        )
        .route(
            "/assets/app.css",
            get(|| asset("text/css", crate::assets::APP_CSS)),
        )
        .route(
            "/assets/app.js",
            get(|| asset("text/javascript", crate::assets::APP_JS)),
        )
        .route(
            "/assets/globe.js",
            get(|| asset("text/javascript", crate::assets::GLOBE_JS)),
        )
        .route(
            "/assets/globe/countries.json",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "application/json"),
                        (header::CACHE_CONTROL, "public, max-age=604800"),
                    ],
                    include_str!("../../assets/globe/countries.json"),
                )
            }),
        )
        .route(
            "/assets/vendor/three-r170.module.min.js",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "text/javascript"),
                        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
                    ],
                    include_str!("../../assets/vendor/three-r170.module.min.js"),
                )
            }),
        )
        .route(
            "/assets/vendor/three-LICENSE.txt",
            get(|| {
                asset(
                    "text/plain",
                    include_str!("../../assets/vendor/three-LICENSE.txt"),
                )
            }),
        )
        .route(
            "/assets/email-logo.png",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "image/png"),
                        (header::CACHE_CONTROL, "public, max-age=86400"),
                    ],
                    include_bytes!("../../assets/email-logo.png").as_slice(),
                )
            }),
        )
        .route("/assets/flags/{file}", get(flag))
        .route("/assets/art/{file}", get(art))
        .route("/assets/fonts/{file}", get(font))
        .route("/assets/dia/{file}", get(diagram))
        .route("/assets/icons/{file}", get(ua_icon))
        .route(
            "/favicon.ico",
            get(|| async {
                (
                    [
                        (header::CONTENT_TYPE, "image/x-icon"),
                        (header::CACHE_CONTROL, "public, max-age=604800"),
                    ],
                    include_bytes!("../../assets/favicon.ico").as_slice(),
                )
            }),
        )
        .route(
            "/favicon.svg",
            get(|| asset("image/svg+xml", include_str!("../../assets/favicon.svg"))),
        );
    if state.config.app {
        app = app
            .route("/login", get(auth::login_form).post(auth::send_link))
            .route("/auth/verify", get(auth::confirm).post(auth::verify))
            .route("/logout", post(auth::logout))
            .route("/app", get(onboarding::home))
            .route(
                "/app/setup",
                get(onboarding::site_form).post(onboarding::create_site),
            )
            .route(
                "/app/sites/{*path}",
                get(onboarding::legacy).post(onboarding::legacy),
            )
            .route("/app/{domain}/setup/script", get(onboarding::script_step))
            .route("/app/{domain}/setup/stack", get(onboarding::stack))
            .route("/app/{domain}/latest-event", get(onboarding::latest_event))
            .route(
                "/app/{domain}/setup/revenue",
                get(onboarding::revenue_step).post(onboarding::save_revenue),
            )
            .route(
                "/app/{domain}/setup/payments",
                get(onboarding::payments_step).post(onboarding::connect_payments),
            )
            .route(
                "/app/{domain}/setup/checkout",
                get(onboarding::checkout_step),
            )
            .route("/app/{domain}/icon", get(dashboard::icon))
            .route("/app/{domain}/live", get(crate::live::poll))
            .route("/source-icons/{host}", get(dashboard::source_icon))
            .route(
                "/app/{domain}/setup/dismiss",
                post(dashboard::dismiss_setup),
            )
            .route("/app/{domain}/ai-test", post(onboarding::ai_test))
            .route(
                "/api/ai-check",
                get(crate::ai_check::settings)
                    .post(crate::ai_check::submit)
                    .options(crate::ai_check::preflight)
                    .layer(axum::extract::DefaultBodyLimit::max(
                        crate::ai_check::MAX_BODY,
                    )),
            )
            .route("/ai-check/{id}", get(crate::ai_check::page))
            .route("/app/{domain}/sample", post(crate::sample::add))
            .route("/app/{domain}/sample/remove", post(crate::sample::remove))
            .route("/app/{domain}", get(dashboard::dashboard))
            .route("/app/{domain}/payments", get(dashboard::payments))
            .route(
                "/app/{domain}/answers/{assistant}",
                get(dashboard::answers::page),
            )
            .route("/app/{domain}/visitors", get(visitor_pages::list))
            .route("/app/{domain}/globe", get(crate::globe::page))
            .route("/app/{domain}/globe/data", get(crate::globe::data))
            .route("/app/{domain}/retention", get(retention_page::page))
            .route(
                "/app/{domain}/clients",
                get(crate::dashboard::clients::page),
            )
            .route("/app/{domain}/share-card", get(crate::share_card::page))
            .route(
                "/app/{domain}/share-card.svg",
                get(crate::share_card::image),
            )
            .route(
                "/app/{domain}/launches",
                get(crate::launches::page).post(crate::launches::create),
            )
            .route(
                "/app/{domain}/launches/remove",
                post(crate::launches::remove),
            )
            .route(
                "/app/{domain}/partners",
                get(crate::partners::page).post(crate::partners::create),
            )
            .route(
                "/app/{domain}/partners/remove",
                post(crate::partners::remove),
            )
            .route("/app/{domain}/links", get(links::page).post(links::create))
            .route("/app/{domain}/links/delete", post(links::delete))
            .route("/app/{domain}/funnels", post(dashboard::save_funnel))
            .route(
                "/app/{domain}/funnels/delete",
                post(dashboard::delete_funnel),
            )
            .route("/app/{domain}/segments", post(dashboard::segments::save))
            .route(
                "/app/{domain}/segments/delete",
                post(dashboard::segments::delete),
            )
            .route(
                "/app/{domain}/segments/preview",
                get(dashboard::segments::preview),
            )
            .route(
                "/app/{domain}/report/segment",
                post(dashboard::report::save_segment),
            )
            .route("/l/{slug}", get(links::follow))
            .route(
                "/app/{domain}/visitors/{visitor_id}",
                get(visitor_pages::timeline),
            )
            .route("/app/{domain}/report", get(dashboard::report::page))
            .route(
                "/app/{domain}/report/note",
                post(dashboard::report::save_note),
            )
            .route(
                "/app/{domain}/report/schedule",
                post(dashboard::report::save_schedule),
            )
            .route(
                "/app/{domain}/report/send",
                post(dashboard::report::send_now),
            )
            .route(
                "/app/{domain}/payments/{provider}/{payment_id}",
                get(dashboard::payment),
            )
            .route(
                "/app/{domain}/settings",
                get(settings::page).post(settings::save),
            )
            .route("/app/{domain}/settings/report", post(settings::save_brand))
            .route("/app/{domain}/settings/public", post(settings::save_public))
            .route(
                "/app/{domain}/settings/revenue",
                post(settings::save_revenue),
            )
            .route(
                "/app/{domain}/settings/timezone",
                post(settings::save_timezone),
            )
            .route("/app/{domain}/settings/client", post(settings::save_client))
            .route("/app/{domain}/settings/ai", post(settings::save_ai))
            .route("/app/{domain}/settings/ai/key", post(settings::save_ai_key))
            .route(
                "/app/{domain}/settings/ai/remove",
                post(settings::remove_ai_key),
            )
            .route("/app/{domain}/settings/ai/run", post(settings::run_ai))
            .route("/app/{domain}/settings/share", post(settings::share))
            .route("/app/{domain}/settings/unshare", post(settings::revoke))
            .route(
                "/app/{domain}/help",
                get(crate::support::page).post(crate::support::send),
            )
            .route("/app/{domain}/account", get(settings::account_page))
            .route("/app/{domain}/account/plan", post(settings::save_plan))
            .route("/app/{domain}/account/team", post(crate::team::invite))
            .route(
                "/app/{domain}/account/team/revoke",
                post(crate::team::revoke),
            )
            .route(
                "/app/{domain}/account/team/remove",
                post(crate::team::remove),
            )
            .route(
                "/invite",
                get(crate::team::confirm).post(crate::team::accept),
            )
            .route("/app/{domain}/account/billing", post(crate::billing::start))
            .route(
                "/app/{domain}/account/billing/cancel",
                post(crate::billing::cancel),
            )
            .route(
                "/app/{domain}/account/billing/resume",
                post(crate::billing::resume),
            )
            .route(
                "/app/{domain}/account/billing/portal",
                post(crate::billing::portal),
            )
            .route("/app/{domain}/account/theme", post(settings::save_theme))
            .route("/app/{domain}/account/sessions", post(auth::logout_others))
            .route("/app/{domain}/account/api-keys", post(settings::create_key))
            .route(
                "/app/{domain}/account/api-keys/revoke",
                post(settings::revoke_key),
            )
            .route("/api/v1/sites", get(api::sites))
            .route("/api/v1/sites/{domain}/overview", get(api::overview))
            .route(
                "/api/v1/sites/{domain}/breakdown/{dimension}",
                get(api::breakdown),
            )
            .route("/api/v1/sites/{domain}/payments", get(api::payments))
            .route("/api/v1/sites/{domain}/retention", get(api::retention))
            .route("/api/v1/sites/{domain}/ai-answers", get(api::ai_answers))
            .route("/api/v1/sites/{domain}/annotations", post(api::annotate))
            .route(
                "/api/v1/sites/{domain}/visitors/{visitor_id}",
                get(api::visitor),
            )
            .route("/mcp", post(mcp::post))
            .route("/api/webhooks/dodo", post(crate::billing::webhook))
            .route(
                "/api/webhooks/lemonsqueezy/{site_id}",
                post(crate::sync::lemonsqueezy_webhook),
            )
            .route(
                "/api/webhooks/creem/{site_id}",
                post(crate::sync::creem_webhook),
            )
            .route(
                "/api/webhooks/revenuecat/{site_id}",
                post(crate::sync::revenuecat_webhook),
            )
            .route("/r/{token}", get(dashboard::report::shared))
            .route("/partner/{token}", get(crate::partners::shared))
            .route("/share/{domain}", get(dashboard::public))
            .route("/share/{domain}/globe", get(crate::globe::public_page))
            .route("/share/{domain}/globe/data", get(crate::globe::public_data))
            .route("/share/{domain}/icon", get(dashboard::public_icon))
            .route("/share/{domain}/badge.svg", get(crate::badge::image))
            .route(
                "/app/{domain}/settings/disconnect",
                post(settings::disconnect),
            )
            .route("/app/{domain}/settings/products", post(settings::products))
            .route("/app/{domain}/settings/alerts", post(crate::alerts::save))
            .route(
                "/app/{domain}/settings/telegram",
                post(crate::telegram::save),
            )
            .route(
                "/app/{domain}/settings/telegram/remove",
                post(crate::telegram::remove),
            )
            .route(
                "/app/{domain}/settings/webhook",
                post(crate::webhooks::save),
            )
            .route(
                "/app/{domain}/settings/webhook/remove",
                post(crate::webhooks::remove),
            );
        app = app.merge(crate::admin::routes());
        if state.config.appsumo.is_some() {
            app = app
                .route(crate::appsumo::PATH, get(crate::appsumo::redeem_page))
                .route("/api/webhooks/appsumo", post(crate::appsumo::webhook));
        }
        if oauth::enabled(&state.config) {
            app = app
                .route(
                    "/.well-known/oauth-protected-resource",
                    get(oauth::protected_resource),
                )
                .route(
                    "/.well-known/oauth-protected-resource/mcp",
                    get(oauth::protected_resource),
                )
                .route(
                    "/.well-known/oauth-authorization-server",
                    get(oauth::authorization_server),
                )
                .route("/oauth/jwks", get(oauth::jwks))
                .route("/oauth/register", post(oauth::register))
                .route(
                    "/oauth/authorize",
                    get(oauth::authorize).post(oauth::consent),
                )
                .route("/oauth/token", post(oauth::token))
                .route(
                    "/app/{domain}/account/apps/revoke",
                    post(settings::revoke_app),
                );
        }
    }
    if state.config.marketing {
        app = app
            .route(
                "/",
                get(|| async { Html(include_str!("../../assets/selfhost.html")) }),
            )
            .route(
                "/agency",
                get(|| async { Html(include_str!("../../assets/agency.html")) }),
            )
            .route("/api/waitlist", post(waitlist::join))
            .route("/waitlist/leave", get(waitlist::leave));
    } else if state.config.app {
        app = app.route("/", get(|| async { Redirect::temporary("/app") }));
    }
    app.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        crate::billing::gate,
    ))
    .layer(axum::middleware::from_fn(error_page))
    .layer(axum::middleware::from_fn_with_state(
        state.clone(),
        crate::markdown::negotiate,
    ))
    .layer(axum::middleware::from_fn_with_state(state.clone(), theme))
    .layer(axum::middleware::from_fn_with_state(
        state.clone(),
        keep_out_of_search,
    ))
    .layer(axum::middleware::from_fn_with_state(
        state.clone(),
        security_headers,
    ))
    .layer(axum::middleware::from_fn_with_state(
        state.clone(),
        mcp_host_only,
    ))
    .layer(axum::middleware::from_fn_with_state(
        state.clone(),
        crate::metrics::count,
    ))
    .with_state(state)
}
