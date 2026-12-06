# Architecture

Virling is one Rust binary: an axum server with SQLite for accounts and settings, and DuckDB for events and payments. This page says where things happen in the code. For what the product does, see [How Virling works](docs/src/how-it-works.md).

## Startup

`main` in `src/main.rs` parses the CLI. `demo`, `bench` and `query` run without a data dir. Every other command opens `virling.sqlite` with `open_sqlite` and runs the migrations in `migrations/`.

`serve` opens `events.duckdb` as `DuckStore::open` (`src/events/duck.rs`), wraps it in `Cached` (`src/cache.rs`), builds `AppState` in `src/app.rs` and serves `app::router` (`src/app/routes.rs`). With `--app` it also spawns the background jobs:

| Job | Every | Does |
| --- | --- | --- |
| `sync::run` | 60 s | Pulls payments from each connected provider and rebuilds attribution |
| `alerts::run`, `telegram::run`, `webhooks::run` | 60 s | Sends new payments and changes on, each tracking what it already sent |
| `dashboard::schedule::run` | 60 s | Weekly report emails |
| `speed::run`, `answers::run` | 1 h | Web vitals cards, AI answers runs that are due |
| `usage::run`, `setup_emails::run`, `billing::run` | 1 h | Hosted only: allowance, setup reminders, plans |
| `favicon::spawn_sources` | on demand | Fetches source icons from a queue |

Most of them loop through `app::every`.

## A page request

Take `GET /app/{domain}`, the dashboard:

1. `src/app/routes.rs` routes it to `dashboard::dashboard` in `src/dashboard/home.rs`.
2. The `Account` extractor in `src/auth.rs` checks the session cookie and sends anyone else to `/login`.
3. `dashboard::load` and `load_in` in `src/dashboard.rs` check that the site belongs to the account and read the basics on a blocking thread.
4. The page reads numbers through the `EventStore` trait (`src/events.rs`). `state.events` is a `Cached<DuckStore>`:
   - `Cached` (`src/cache.rs`) keeps each result per site and arguments until that site's data changes.
   - `DuckStore` (`src/events/store.rs`) first tries the site's in-memory index through `indexed`, and falls back to SQL in `src/stats/` on a pooled read connection.
5. askama renders `templates/dashboard.html`. Charts are SVG built on the server by `src/chart.rs`. The `theme` middleware in `src/app.rs` sets the theme on every page.

API (`src/api.rs`) and MCP (`src/mcp.rs`) requests take the same store path with an API key or OAuth token instead of a cookie.

## A tracked event

`v.js` (built from `assets/v.src.js`) posts to `/api/event`, handled by `collect` in `src/ingest/collect.rs`:

1. Bot user agents are dropped. Known AI crawlers are counted in SQLite by `src/crawlers.rs`.
2. The site is looked up, ignored IPs are skipped and the per-site rate limit applies.
3. `channel::classify` (`src/channel.rs`) sorts the visit into a channel. The visitor ID comes from the cookie or from the daily salted hash, and `src/ingest.rs` assigns the session.
4. Automated browsers go to `bot_events` instead of `events`. `src/live.rs` records who is on the site.
5. A write slot is taken (503 when all 64 are busy) and the events go to `insert_events`. Concurrent inserts share one queue, and one writer commits them in a single transaction (`write_events` in `src/events/duck.rs`). Touch rows for first pageviews are batched in `src/events/touches.rs` and flushed within a second.
6. `Indexes::apply` (`src/index/indexes.rs`) appends the events to the sites' loaded indexes. `Cached` bumps the site's generation at most every 5 s, which also wakes dashboards waiting on the `/live` long poll.

## A payment

1. `sync::run` (`src/sync.rs`) calls each integration every minute. `src/providers/mod.rs` dispatches to one module per provider, each with `check_key`, `fetch` and `subscriptions`. A run reads at most 50 pages and saves its cursor in `integrations.sync_cursor`.
2. LemonSqueezy, Creem and RevenueCat also push to `/api/webhooks/{provider}/{site_id}`, handled in `src/sync.rs`.
3. `sync::store` converts amounts to USD, fills in identified visitors (`src/identify.rs`) and calls `upsert_payments`. Its body is in `src/events/payments.rs`: it writes the rows, marks attribution dirty, marks renewals and tells the index.
4. Attribution is rebuilt with the SQL in `src/events.rs` (`REBUILD_ATTRIBUTION`): each payment's visitor is matched to a session from `touches`, with trials as a fallback, and renewals keep the first payment's credit.
5. Alerts, Telegram and webhooks pick the payment up on their next 60 s round.

`/api/webhooks/dodo` and `/api/webhooks/appsumo` are for Virling's own hosted billing, not for customers' payments.

## Where heavy work is done ahead

Pages and API calls must stay under 10 ms, so nothing scans all events on a request:

- `SiteIndex` (`src/index.rs`, `src/index/`): each site's sessions, pageviews, goals and payments in compact arrays, loaded in the background from a DuckDB snapshot and kept under a memory cap (`VIRLING_INDEX_MB`). Its `memo` shares partial results between the reads of one page.
- `src/index/days.rs` keeps per-day values across appends, and `src/index/ranges.rs` links each visitor's sessions so long ranges stay cheap.
- `Cached` (`src/cache.rs`) keeps up to 2,000 read results.
- Rollups in SQLite: `speed_cards` (hourly), `crawler_days` and `crawler_pages` (per hit), `usage_months` (hourly), AI answers results, and favicons in `site_icons` and `source_icons`.

## Storage

- SQLite (`migrations/`): accounts, sign-in sessions, team members, sites, integrations and their keys (encrypted by `src/crypto.rs`), alerts, webhooks, API keys, OAuth, funnels, segments, links, rollups, billing.
- DuckDB (tables created in `DuckStore::open`): events, bot_events, imported, reads, vitals, js_errors, payments, trials, subscriptions, touches, first_touches, attribution.

## Module map

| Area | Modules |
| --- | --- |
| Entry and wiring | `main.rs`, `app.rs`, `app/routes.rs` |
| Ingest | `ingest.rs`, `ingest/`, `channel.rs`, `ua.rs`, `crawlers.rs`, `identify.rs`, `live.rs` |
| Storage and reads | `events.rs`, `events/`, `index.rs`, `index/`, `cache.rs`, `stats.rs`, `stats/`, `retention.rs`, `imported.rs` |
| Payments | `sync.rs`, `providers/`, `fx.rs` |
| App pages | `dashboard.rs`, `dashboard/`, `onboarding.rs`, `settings.rs`, `visitors.rs`, `visitor_pages.rs`, `chart.rs` |
| Outbound | `alerts.rs`, `telegram.rs`, `webhooks.rs`, `mail.rs`, `answers.rs` |
| Access | `auth.rs`, `api.rs`, `mcp.rs`, `oauth.rs`, `team.rs`, `admin.rs` |
| Hosted only | `billing.rs`, `usage.rs`, `setup_emails.rs`, `appsumo.rs` |
| Tools | `query.rs` (CLI client), `bench.rs`, `demo.rs` |

`worker/` is the Cloudflare Worker for virling.com. It shares a few files with the server through `#[path]` modules.

Tests sit next to their code: inline `mod tests`, or a sibling `tests.rs` when the file would pass 700 lines. Server-wide tests are in `src/tests/`.
