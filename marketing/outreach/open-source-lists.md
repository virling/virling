# Open source and self-hosted list entries

Drafts for the founder to submit by hand. Nothing here has been sent. Rules were read from each list on 2026-12-02; check them again before submitting, and open one pull request per list.

Facts used: open source under AGPLv3, free to self-host or hosted by us, connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, and the load test on 2026-10-31 (one vCPU and 1 GB of RAM: 100,000 pageviews at 2,829 a second with none failed and a p99 of 34 ms, 157 MB of memory after the ingest, dashboard queries at 0.6 to 7.6 ms median). The first release, v0.1.0, was 2026-10-13.

## Short description

Reuse this where a list asks for one (147 characters):

> Open-source revenue attribution under AGPLv3. Shows which traffic channel brings paying customers, not just visitors. Free to self-host, or hosted.

## Targets

### 1. Awesome Micro-SaaS

- URL: https://github.com/toofast1/awesome-micro-saas
- Section: Analytics & Insights, at the end (V sorts last).
- Rules: alphabetical, `* [Name](URL) - Short description ending with a period.`, at most 15 words, no marketing words, no affiliate links.
- Entry:

```
*   [Virling](https://virling.com/) - Open-source revenue attribution that shows which traffic channel brings paying customers.
```

- PR description: Adds Virling to Analytics & Insights. It is open source under AGPLv3 and links each payment from Stripe, Paddle, Polar and other providers to the visit that came before it, so a founder sees revenue per channel. I work on Virling.

### 2. Awesome Indie Dev Tools

- URL: https://github.com/Alex0x47/awesome-indie-hackers-tools
- Section: Analytics and Data, at the end, with a blank line before it like the other entries.
- Rules: any tool useful to indie developers, your own or not, by pull request or through the indiedev.tools directory; format `- [Name](URL) - Description.`
- Entry:

```
- [Virling](https://virling.com/) - Open-source revenue attribution under AGPLv3. Shows which traffic channel brings paying customers, not just visitors. Free to self-host, or hosted.
```

- PR description: Adds Virling to Analytics and Data. It connects to the payment provider an indie developer already uses (Stripe, Paddle, Polar, Dodo Payments, Creem, RevenueCat and others) and shows revenue next to traffic for each channel. It is open source and free to self-host; I work on it.

### 3. Awesome Solo Founder OSS

- URL: https://github.com/princepal9120/awesome-solo-founder-oss
- Section: Analytics and feedback, as the last row of the table.
- Rules: open source, useful to one-person teams, maintained and documented, one category per tool, canonical GitHub URL, short factual text with no hype and no star counts.
- Entry:

```
| [Virling](https://github.com/virling/virling) | Revenue attribution: which channel brings paying customers |
```

- PR description: Adds Virling (AGPL-3.0) to the analytics category. It ties each payment from Stripe, Paddle, Polar, Dodo Payments and others to the visit before it, and runs as one binary on a small server: in a load test limited to one vCPU and 1 GB of RAM it ingested 100,000 pageviews at 2,829 a second with none failed. I work on Virling.

### 4. Awesome Indie Hacker Tools

- URL: https://github.com/iAmCorey/awesome-indie-hacker-tools
- Section: 统计分析 at the end in README.md and README_zh.md, and Analytics at the end in README_en.md. All three files get the line in the same pull request.
- Rules: pull requests and issues welcome for tools and fixes; each entry is `- [Name](URL): description`, ending with a note on free and paid plans.
- Entry for README.md and README_zh.md:

```
- [Virling](https://virling.com/): 开源的收入归因工具（AGPLv3），把每笔付款关联到之前的访问，显示哪个流量渠道带来付费客户。支持 Stripe、Paddle、Shopify、WooCommerce 等。可免费自托管，也提供付费的托管服务。
```

- Entry for README_en.md:

```
- [Virling](https://virling.com/): Open-source revenue attribution (AGPLv3) that links each payment to the visits before it, showing which traffic channel brings paying customers. Connects to Stripe, Paddle, Shopify, WooCommerce and more. Can be self-hosted for free, also offers paid hosting services.
```

- PR description: Adds Virling to the analytics section in all three READMEs. It is an open-source revenue attribution tool that links payments from Stripe, Paddle, Shopify, WooCommerce and others to the traffic channel that brought the customer. Self-hosting is free; I work on it.

### 5. Indie Hacking Awesome

- URL: https://github.com/lincolixavier/awesome-indie-hackers
- Section: Analytics, at the end.
- Rules: no written contribution rules; entries are Portuguese, `- **[Name](URL):** description.`
- Entry:

```
- **[Virling](https://virling.com/):** atribuição de receita open source (AGPLv3), mostra qual canal de tráfego traz clientes pagantes. Self-host grátis ou versão hospedada.
```

- PR description: Adiciona o Virling na seção Analytics. É open source (AGPLv3), conecta com Stripe, Paddle, Polar e outros provedores e mostra quanto cada canal de tráfego gerou em receita. Eu trabalho no Virling.

### 6. Awesome Marketing

- URL: https://github.com/bestofmarketing/awesome-marketing
- Section: Analytics and Reporting, Web Analytics, at the end (V sorts last).
- Rules: any marketing tool not yet listed, by pull request, placed alphabetically; entries follow `- [Name](URL) - Review - Description.`
- Entry:

```
  - [Virling](https://virling.com) - Review - Open-source revenue attribution that shows which traffic channel brings paying customers, not just visitors.
```

- PR description: Adds Virling to Web Analytics. It links each payment from Stripe, Paddle, Shopify, WooCommerce and other providers to the visit before it, so marketers can compare channels by revenue instead of visits. It is open source under AGPLv3; I work on it.

### 7. Awesome Growth Hacking

- URL: https://github.com/bekatom/awesome-growth-hacking
- Section: Tools, at the end.
- Rules: no written contribution rules; entries are `* [Name](URL) - Description`, newest at the bottom.
- Entry:

```
* [Virling](https://github.com/virling/virling) - Open-source revenue attribution: see which channel, launch or post brought paying customers, not just traffic (AGPL-3.0)
```

- PR description: Adds Virling to Tools. It answers which growth experiment made money by joining each payment from Stripe, Paddle, Polar and other providers to the visit that came before it. It is open source and free to self-host; I work on it.

## Already listed

- Awesome Analytics (https://github.com/oxnr/awesome-analytics): Virling is already in Attribution tracking; a second entry would be a duplicate.
- Open Source Alternatives (https://www.opensourcealternatives.to): already listed, its badge is in the README.

## Skipped

- Awesome Selfhosted (https://github.com/awesome-selfhosted/awesome-selfhosted-data): first release must be more than four months old; resubmit after 2027-02-13.
- Awesome Privacy, Lissy93 (https://github.com/Lissy93/awesome-privacy): needs a repo and first stable release at least four months old and 100 or more stars.
- Awesome Privacy, pluja (https://github.com/pluja/awesome-privacy): needs six months of steady work and an existing user base; a fresh repo with few stars is declined.
- Awesome Rust (https://github.com/rust-unofficial/awesome-rust): needs 50 GitHub stars or 2,000 crates.io downloads.
- Awesome OSS Alternatives (https://github.com/RunaCapital/awesome-oss-alternatives): needs 100 or more GitHub stars.
- Awesome Docker (https://github.com/veggiemonk/awesome-docker): only accepts projects that exist to improve Docker, not software that ships as an image.
- Awesome Startup Tools (https://github.com/Ibexoft/awesome-startup-tools-list): needs an established track record and a permanent free hosted plan; new tools are declined.
- Awesome Stripe (https://github.com/awelist/awesome-stripe): declines self-promotion and early-stage projects.
- Awesome Indie (https://github.com/mezod/awesome-indie): no self-promotion.
- Awesome Marketing Tools (https://github.com/tractiongroup/awesome-marketing-tools): tools must be widely used or recognised in marketing.
- Awesome Shopify (https://github.com/julionc/awesome-shopify): only Shopify development resources.
- Awesome Open-source Alternatives (https://github.com/diegoleme/awesome-open-source-alternatives), Awesome Open Source SaaS Alternatives (https://github.com/Anil-matcha/awesome-open-source-saas-alternatives) and The Alt Stack (https://github.com/altstackHQ/altstack-data): entries are filed under the paid product they replace, which would name a competitor; the first also asks brand-new projects to come back later and the last wants real-world traction.
