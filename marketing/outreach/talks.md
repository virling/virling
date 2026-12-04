# Meetup and conference talk proposals

Drafts for the founders to submit by hand. Nothing here has been submitted, and no account has been made. Each call for proposals was read on 2026-12-04; open it again before submitting, since deadlines and formats change.

Facts used, only where they fit: open source under AGPLv3, free to self-host or hosted by us, one Rust binary with embedded SQLite and DuckDB, connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, a CI benchmark on every pull request that fails when a route's p95 is over its budget, and the load test on 2026-10-31 (one vCPU and 1 GB of RAM: 100,000 pageviews at 2,829 a second with none failed and a p99 of 34 ms, 157 MB of memory after the ingest, dashboard queries at 0.6 to 7.6 ms median).

Do not pitch "attribution without cookies". Linking a payment to a visit needs the first-party `virling_vid` cookie; in cookieless mode new payments are Unattributed (https://docs.virling.com/track/cookieless.html).

Links: signup https://app.virling.com/login, self-host https://virling.com/self-host, source https://github.com/virling/virling.

## Community rules

| Event | Promotion rule | What the drafts do |
| --- | --- | --- |
| WordCamp Asia, WordCamp Vienna | "Sales presentations, product promotions, or marketing pitches are not a good fit for WordCamp" (WordCamp Asia call; Vienna's call does not say, treat it the same) | Teach a method that works without Virling; name it once as the speaker's project |
| Business of Software | No applications from agencies on behalf of clients or from paid speakers; speakers almost always have attended before | Apply as a founder with a lesson, not a product |
| RustWeek, Rust Berlin, LinuxFest Northwest, Conf42 | Technical talks on Rust or free and open source software | Talk about the code and the trade-offs; the product is the example |
| MicroConf | Not stated; the speaker form loads only in a browser | Read the form before applying |

## Summary

| # | Event | Date and place | Deadline | Format | Fits |
| --- | --- | --- | --- | --- | --- |
| 1 | RustWeek 2027 | 24 to 29 May 2027, Utrecht | 2027-01-10 | In person, talk | Developers |
| 2 | LinuxFest Northwest 2027 | 23 to 25 April 2027, Bellingham, WA | 2027-01-15 | In person, talk | Developers, self-hosters |
| 3 | Rust Berlin meetup | Monthly, Berlin | Rolling | In person, meetup talk | Developers |
| 4 | Conf42 Database DevOps 2027 | 27 May 2027 | 2027-04-29 | Online, pre-recorded | Developers |
| 5 | WordCamp Vienna 2027 | 2 and 3 April 2027, Vienna | 2027-01-15 | In person, talk or workshop | Stores, agencies |
| 6 | WordCamp Asia 2027 | 9 to 11 April 2027, Penang | 2027-01-31 | In person, lightning, talk or workshop | Stores, agencies, developers |
| 7 | Business of Software | BoS Europe 12 and 13 April 2027, Cambridge UK | Rolling | In person or online | SaaS |
| 8 | MicroConf US 2027 | 18 to 20 April 2027, Austin, TX | Not stated | In person | SaaS |

## Developers

### 1. RustWeek 2027

- URL: https://2027.rustweek.org/cfp, submit at https://sessionize.com/rustweek-2027/
- Deadline: "The call closes Jan 10, 2027 at 23:59 CET."
- Format: in person in Utrecht, 24 to 29 May 2027. Two days of talks in three tracks (25 and 26 May), one workshop day; about 30 talks are picked from the call. The site lists an Industry Track. Sessionize shows the event fee as "free for speakers".
- Fits: developers. "We focus on Rust, but adjacent topics could be interesting as well ... in-depth technical talks are very welcome."
- Proposal: C, as a regular talk.

### 2. LinuxFest Northwest 2027

- URL: https://sessionize.com/linuxfest-northwest-2027 (linked from https://www.linuxfestnorthwest.org/)
- Deadline: 2027-01-15, 23:59 Pacific.
- Format: in person at Bellingham Technical College, 23 to 25 April 2027. Free to attend; "free for speakers". Co-produced by Bellingham Makerspace, the BTC IT department and Jupiter Broadcasting.
- Fits: developers and self-hosters. Topics include "free/libre and open source topics, as well as Linux distributions & applications, licensing ... DevOps ... and privacy".
- Proposal: B, or C for a more technical crowd.

### 3. Rust Berlin meetup

- URL: https://www.meetup.com/rust-berlin/, speaker form https://docs.google.com/forms/d/10KAfHA69qoBQ51cHJqsp8aIbJAsUUSxAuOvIqMgIels/viewform
- Deadline: rolling.
- Format: in person only: "at the moment, we don't accept submissions for talks to be presented virtually." The group also runs online Hack and Learn evenings, which have no talks.
- Fits: developers. The form welcomes newcomers and first-time speakers.
- Proposal: C, cut to the length the organisers give.

### 4. Conf42 Database DevOps 2027

- URL: https://www.conf42.com/dbd2027, submit at https://cfp.ninja/e/conf42-dbd-2027 (needs a cfp.ninja sign-in)
- Deadline: 2027-04-29, 23:59 UTC.
- Format: online only and pre-recorded; "All talks premiere on YouTube on the event day and stay available on demand". Free; no travel, hotel or honorarium.
- Fits: developers. Wanted topics include "Architecture and design choices, and how those decisions played out in real-world systems" and "Performance, scalability, reliability, and tuning work, explained through concrete examples."
- Proposal: C. The recording stays on YouTube, so it is the one target here that gives a lasting link without travel.

## Stores and agencies

### 5. WordCamp Vienna 2027

- URL: https://vienna.wordcamp.org/2027/en/speakers/call-for-speakers/
- Deadline: 2027-01-15.
- Format: in person at the Altes AKH, University of Vienna campus. Talks on Saturday 3 April, about 25 minutes plus 10 for questions, in English or German; workshops on Friday 2 April, about 80 minutes. First-time speakers are welcome; one submission per talk.
- Fits: store owners and agencies on WordPress and WooCommerce. The call lists "Business & marketing" and "Privacy by design: Data protection as a chance for WordPress" among its example topics.
- Proposal: A, with the WooCommerce example (the order meta snippet from https://docs.virling.com/payments/woocommerce.html). A workshop version fits too: attendees add the visitor ID to a test order and build revenue by channel from an export.

### 6. WordCamp Asia 2027

- URL: https://asia.wordcamp.org/2027/call-for-speakers/
- Deadline: 2027-01-31.
- Format: in person at PWCC, Penang, 9 to 11 April 2027. Lightning talk 15 minutes without questions; regular talk 40 minutes (30 plus 10 for questions); joint talk; workshop 90 to 150 minutes. All sessions in English. First-time speakers may add a 5 to 10 minute video introducing the session.
- Fits: stores, agencies and developers; "Business and Marketing" is one of the listed topic areas.
- Rule: "We're looking for talks that share knowledge rather than sell products."
- Proposal: A as a lightning talk or a regular talk, with the WooCommerce example.

## SaaS founders

### 7. Business of Software

- URL: https://businessofsoftware.org/speaking-at-business-of-software/, application form https://docs.google.com/forms/d/e/1FAIpQLScIT_8Ho3edZS4EoLLziEOBCcHno8eTOvu1bJ8GR-HyqZp7Aw/viewform
- Deadline: rolling: "You can apply to speak at any time. We do not have a fixed deadline."
- Format: the form asks whether you want to speak "In-person", "Online" or "Either". Next event on the site: BoS Europe 2027, 12 and 13 April, Cambridge UK, one stage.
- Fits: SaaS founders. Selection is by "Content, Authority, Reach, Engagement"; the form asks for a video of the speaker and says selected speakers have almost always attended before. A long shot until a founder has attended and has a recording to share.
- Proposal: B or A. The form wants a title, what attendees will learn, a speaking video and "How will your involvement help us sell tickets?"

### 8. MicroConf US 2027

- URL: https://microconf.com/us-flagship, speaker form https://forms.microconf.com/t/oQ78W9Zw6Uus (titled "Call for Speakers")
- Deadline: not stated on the event page; the form renders only in a browser, so its questions and any deadline were not read.
- Format: in person in Austin, TX, 18 to 20 April 2027. The page lists invited founders and operators, "More Speakers and sessions to be announced soon". MicroConf Europe runs 3 to 5 October 2027 in Dubrovnik (https://microconf.com/europe).
- Fits: SaaS founders ("entrepreneurship and B2B SaaS").
- Proposal: A, with Stripe and Paddle examples.

## Proposals

Each abstract is 80 to 150 words. Replace [Name] and fill the bio from the founder's own record; do not add titles, past talks or numbers that are not true.

### A. Which channel paid? Joining visits to payments

Title: Which channel paid? Joining every visit to the payment that followed

> Analytics counts visitors; the bank counts payments. Most founders and store owners still judge channels by traffic, because nothing joins the two. This talk shows how to join them. Give each visitor a random first-party ID, carry it into checkout as order or payment metadata, then match every payment, refund and renewal back to the visits before it. Credit the last visit that had a real source inside a lookback window, so a buyer who found you on a forum and came back by typing your address does not count as Direct. You will leave with a method that works with tagged links, one first-party cookie and your payment provider's export, and with the cases where it breaks: blocked cookies, cross-domain checkouts and long trials. Examples come from Stripe, Shopify and WooCommerce.

For WordCamps, swap the last sentence for: "Examples use WooCommerce: a few lines of PHP that store the visitor ID on each order, and a report of revenue by channel with refunds taken off."

### B. Building an AGPL product you can self-host

Title: Open source and paid: running an AGPL product with a self-host option

> Virling is revenue attribution software released under AGPLv3. Anyone can self-host it for free, and we also run it as a hosted service. This talk is about what that choice means in practice. We cover the trade-offs of a copyleft licence for a product others could host, keeping one codebase for self-hosters and the hosted plan, and building in public when every commit is visible. One design rule keeps self-hosting cheap: a single Rust binary with embedded storage and no external database or cache to run. In a load test limited to one vCPU and 1 GB of RAM it took 100,000 pageviews at 2,829 a second with none failed. For anyone thinking of releasing a product as open source and still charging for it.

### C. One Rust binary, two embedded databases

Title: One binary, two embedded databases: an analytics server in Rust

> Self-hosted software lives or dies by how hard it is to run. Virling, an open-source revenue attribution server, ships as one Rust binary: SQLite for accounts and settings, embedded DuckDB for events, and no other service to install. This talk walks through the choices behind that: splitting transactional and analytical data between two embedded engines, keeping ingest fast on a single vCPU, precomputing the heavy work so dashboard queries stay fast, and a benchmark on every pull request that fails when a route's p95 goes over its budget. In a load test on one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with a p99 of 34 ms, using 157 MB of memory, and answered dashboard queries at 0.6 to 7.6 ms median.

### Speaker bio

> [Name] is a co-founder of Virling, open-source revenue attribution software that shows which marketing channels bring paying customers. Virling is free to self-host under AGPLv3, or hosted. [One true line about the founder's background.] https://virling.com/

## Checked and left out

- FOSDEM 2027 (https://fosdem.org/2027/news/): main track closed 16 November 2026; Rust devroom 20 November, Community devroom 1 December, Decentralized Internet and Privacy devroom 2 December.
- Rust Nation UK 2027 (https://www.rustnationuk.com/call-for-papers): "Submissions have closed".
- SCaLE 24x, 1 to 4 April 2027: call closed 1 November 2026.
- FOSS Backstage 2027 (https://program.foss-backstage.de/fossback27/cfp): proposals were due 8 November 2026.
- CfgMgmtCamp 2027: configuration management audience; second wave of its call is open but the fit is weak.
- State of Open Con 2027 (https://stateofopencon.com/soocon27cfp/): call "Coming soon".
- Open Source Summit North America 2027, 17 to 19 May, Vancouver: save the date only, no call yet.
- EuroRust 2027 (13 to 16 October, Prague) and Oxidize 2027 (14 to 16 September, Berlin): no call announced yet; check again in spring.
- WordCamp Europe 2027 (27 to 29 May, Málaga): only the call for media partners is open; speakers not yet.
- WordCamp US 2027: "in the early planning stages".
- OSA Con: no 2027 edition announced.
- eCommerce Expo London 2027 (https://ecommerceexpo.co.uk/become-speaker): speaker slots are for retailers and brands; "solution providers" are sent to the paid exhibitor route.
- eCommerce Berlin Expo 2027: no speaker application found on the site.
- DuckCon #8 (7 April 2027, Amsterdam): no call for talks on the event page.
- Rust London User Group: no speaker route on its Meetup page; organisers can only be messaged with a Meetup account.
- Rust meetup Linz: its Sessionize call closed on 2025-03-01 and the last meetup was in January 2024.
- Texas Linux Fest 2027 (17 and 18 September, Austin): no call yet.
