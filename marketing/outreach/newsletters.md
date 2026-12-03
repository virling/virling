# Newsletter and roundup submissions

Drafts for the founder to send by hand. Nothing here has been sent, posted, submitted or signed up for. Each newsletter's public pages were read on 2026-12-02; forms that did not render or sit behind a sign-in could not be read, so check every form again before submitting.

Facts used: open source under AGPLv3, free to self-host or hosted by us, one Rust binary with embedded storage for Linux, macOS or Docker, connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, and the load test on 2026-10-31 (one vCPU and 1 GB of RAM: 100,000 pageviews at 2,829 a second with none failed and a p99 of 34 ms, 157 MB of memory after the ingest, dashboard queries at 0.6 to 7.6 ms median). The latest release is v0.3.0, 2026-10-30.

## Summary

| Newsletter | How to submit | Covers |
| --- | --- | --- |
| Self-Host Weekly (selfh.st) | Form at https://selfh.st/submit/ | New self-hosted software and releases, every Friday |
| FossFeed (The Burn Report) | Form at https://fossfeed.com/submit | Open-source, self-hostable apps; weekly New Arrivals |
| Console | Email hello@console.dev | Beta and pre-1.0 developer tools, every Thursday |
| This Week in Rust | Post on r/rust; editors pick from there | Rust project and tooling updates, weekly |
| Rust Bytes | Email rustaceanseditors@gmail.com | One open-source Rust project in Project Spotlight, weekly |
| Changelog News | Form at https://changelog.com/news/submit, sign-in needed | Links developers find interesting; latest issue 2026-04-29 |

## Release-only targets

- Self-Host Weekly, Software Updates: one line per release. v0.3.0 (2026-10-30) is already a month old; send the next published release on https://virling.com/changelog the week it ships. New Software takes Virling now.
- Console: lists only early access, alpha, beta or pre-1.0 tools, and stable releases are not eligible. v0.3.0 is pre-1.0, so it fits until a 1.0 release.
- This Week in Rust, Project/Tooling Updates: picked from r/rust posts. A release post fits best; use the v0.3.0 notes or the next release.

## Targets

### 1. Self-Host Weekly (selfh.st)

- Submit: https://selfh.st/submit/ ("Submit Content"). The form fields did not render when read; fill whatever it asks with the copy below.
- Publishes: a weekly newsletter on self-hosted software, "new apps, notable releases, news and guides, every Friday". New Software and Software Updates are one line per entry: name, tag and a short description. Content Spotlight is one project in three or four sentences.
- Copy:
  - Name: Virling
  - Tag: Analytics
  - One line: Open-source revenue attribution that shows which traffic channel brings paying customers, in one Rust binary with embedded storage.
  - Longer, for Content Spotlight:

> Virling ties each visit to the payment that followed, so you see revenue per channel, page and country instead of only visitor counts. It connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, with read-only keys where the provider allows. It runs as one binary with embedded storage on Linux, macOS or Docker, with no Postgres, ClickHouse or Redis to run, and in a load test limited to one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with none failed. AGPLv3, free to self-host.
>
> Source: https://github.com/virling/virling
> Self-hosting: https://virling.com/self-host

### 2. FossFeed (The Burn Report)

- Submit: https://fossfeed.com/submit. Fields: GitHub repository, project name, description, tags (optional), website (optional). A moderator reviews it before it is published.
- Publishes: a directory of open-source, self-hostable apps and a weekly email with New Arrivals, Underrated and Firewire sections. The page does not say that an approved app goes into the email; it may only reach the directory.
- Rule: "This must be open-source and self-hostable to be accepted."
- Copy:
  - GitHub repository: https://github.com/virling/virling
  - Project name: Virling
  - Description:

> Open-source revenue attribution. Virling links each payment from Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem or RevenueCat to the visits before it, so you see which traffic channel brings paying customers, not just visitors. One Rust binary with embedded storage for Linux, macOS or Docker; a backup is copying one folder. AGPLv3, free to self-host.

  - Tags: analytics, revenue, self-hosted, rust, stripe
  - Website: https://virling.com/self-host

### 3. Console

- Submit: email hello@console.dev (from https://console.dev/selection-criteria).
- Publishes: a weekly review of two or three developer tools, each with "What we like" and "What we don't like", plus one-line Betas and previews. No sponsored reviews.
- Rules: the primary user must be a developer; a developer must be able to try it without speaking to anyone; only early access, alpha, beta or pre-1.0 releases.
- Fit: v0.3.0 is pre-1.0. The primary user is a founder who adds a script tag and connects a payment provider; say plainly that it is for developers who run their own product, and let them decide.
- Email:

```
Subject: Virling, open-source revenue attribution (v0.3.0, pre-1.0)

Hi,

Virling is an open-source (AGPLv3) revenue attribution tool for developers who sell their own product: it links each payment to the visits before it, so you see which traffic channel brings paying customers, not just visitors.

What may be useful to your readers: it is one Rust binary with embedded storage for Linux, macOS or Docker, with no database to run. It reads Stripe, Paddle, Polar, Dodo Payments, Shopify, WooCommerce, Creem and RevenueCat, with read-only keys where the provider allows. In a load test limited to one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with none failed, and dashboard queries ran at 0.6 to 7.6 ms median; the script to rerun it is in the repo.

The current release is v0.3.0. Self-hosting is free; there is also a hosted plan with a 14-day free trial.

Source: https://github.com/virling/virling
Load test write-up: https://virling.com/blog/self-hosted-analytics-what-it-takes

Thanks,
```

### 4. This Week in Rust

- Submit: Project/Tooling Updates no longer takes pull requests; the editors take those links from r/rust (repo issue 8575). Post on r/rust and follow its rules against bare code dumps; inclusion is at the editors' discretion. Crate of the Week is for crates, and Virling is not on crates.io, so it does not apply.
- Publishes: sectioned lists of one-line links with no blurb beyond the title.
- Rules: no paywalled pages, nothing that needs an email to read; community links must be written by people.
- Covers releases: post when a release ships and link its notes.
- Post title: Virling v0.3.0: open-source revenue attribution in one Rust binary
- Post body:

> Virling links each payment to the visits before it, so a site owner sees which traffic channel brings paying customers. It is AGPLv3 and runs as one Rust binary with embedded storage, on Linux, macOS or Docker.
>
> v0.3.0 adds Paddle, Creem and RevenueCat as payment providers, a last-touch attribution model, a cookieless-until-consent mode and lifetime value by first source on the Retention page.
>
> In a load test limited to one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with none failed, a p99 of 34 ms and 157 MB of memory after the ingest. The test script and write-up are public if you want to rerun it.
>
> Source: https://github.com/virling/virling
> Write-up: https://virling.com/blog/self-hosted-analytics-what-it-takes

### 5. Rust Bytes

- Submit: no submission form; the About page at https://weeklyrust.substack.com/about invites email to rustaceanseditors@gmail.com.
- Publishes: a weekly, light-hearted Rust newsletter with a main topic, a Rust challenge, ten handpicked links and a Project Spotlight on "a remarkable open-source project written in Rust".
- Email:

```
Subject: Project Spotlight idea: Virling, revenue attribution in Rust

Hi,

Virling is an open-source (AGPLv3) revenue attribution server written in Rust. It links each payment from Stripe, Paddle, Polar and other providers to the visits before it, so you see which traffic channel brings paying customers.

It ships as one binary with embedded storage, with no Postgres, ClickHouse or Redis to run. In a load test limited to one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with none failed and used 157 MB of memory after the ingest.

Source: https://github.com/virling/virling
How the load test was run: https://virling.com/blog/self-hosted-analytics-what-it-takes

Thanks,
```

### 6. Changelog News

- Submit: https://changelog.com/news/submit, after signing in. Fields: URL, title, "What's interesting about it?" (Markdown).
- Publishes: a weekly list of links with short blurbs, read out as a podcast. Submitting your own work is encouraged; commercial products and services are not taken (sponsorship is the route for those), nor how-tos.
- Caveat: the newest issue on the site is #185, 2026-04-29, so it may be paused. Check for a newer issue before signing in.
- Copy:
  - URL: https://github.com/virling/virling
  - Title: Virling: open-source revenue attribution in one Rust binary
  - What's interesting about it:

> Most analytics count visitors; Virling links each payment to the visits before it, so you see which channel brings paying customers. It is AGPLv3, runs as one Rust binary with embedded storage, and in a load test limited to one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with none failed. Write-up: https://virling.com/blog/self-hosted-analytics-what-it-takes

## Skipped

- TLDR (https://tldr.tech/): no link submission page found, only advertising.
- Hacker Newsletter (https://hackernewsletter.com/): curated from Hacker News, no submission route.
- Pointer (https://www.pointer.io/): writing for engineering leaders; only sponsorship is offered.
- Heavybit DevTools Digest (https://www.heavybit.com/devtoolsdigest): no submission route stated.
- Rust Trends (https://rust-trends.com/): no submission route; the contact form is for questions, ideas and sponsorship.
- LibHunt newsletters and Indie Hackers: their sites refused automated reads; check them by hand.
