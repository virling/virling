# Forum answers for founders and store owners

Drafts for the founder to post by hand. Nothing here has been posted, and no account has been made. Each thread was opened on 2026-12-02; open it again before answering, check that it still takes replies, and read any newer replies so the answer does not repeat them.

Every answer solves the question with free methods first. Virling is named at most once, as "I work on", and only where the community allows a disclosed mention. Facts used if Virling comes up: open source under AGPLv3, free to self-host or hosted by us, connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, and the load test on 2026-10-31 (one vCPU and 1 GB of RAM: 100,000 pageviews at 2,829 a second with none failed and a p99 of 34 ms, 157 MB of memory after the ingest, dashboard queries at 0.6 to 7.6 ms median).

## Community rules

| Community | Self-promotion rule | What the drafts do |
| --- | --- | --- |
| Shopify Community | No product or app promotion or promotional links outside the "Ask and Offer" board, even when asked for a recommendation (https://community.shopify.com/guidelines) | No Virling mention, no virling.com link |
| WordPress.org forums | "The forums are not a venue to promote your own (or others') plugins, themes, websites or services" (https://wordpress.org/support/guidelines/#do-not-advertise-on-the-support-forums) | No Virling mention, no virling.com link |
| Stack Overflow | A mention of your own product must disclose the affiliation and fit the question (https://webmasters.stackexchange.com/help/promotion, the network-wide policy) | One disclosed mention, one link |

## Summary

| # | Thread | Community | Posted | Asker | Virling mention |
| --- | --- | --- | --- | --- | --- |
| 1 | 70% of sales referred by our own site? | Shopify Community | 2026-04-24 | Store owner | No |
| 2 | Is it possible to know if visitor came from IA or google? | Shopify Community | 2026-04-10 | Store owner | No |
| 3 | Shopify Order Attribution Anomaly | Shopify Community | 2025-12-09 | Store owner | No |
| 4 | Shopify conversion tracking issues with Meta ads | Shopify Community | 2025-09-30 | Store owner | No |
| 5 | Report showing first attribution by order with sales value | Shopify Community | 2025-04-27 | Store owner | No |
| 6 | Blog article conversions? | Shopify Community | 2025-04-27 | Store owner | No |
| 7 | Tracking Issues: Sales Misattributed as Direct | Shopify Community | 2024-10-28, replies to 2025-10 | Store owner | No |
| 8 | Orders Attributed as Unknown | WordPress.org, WooCommerce | 2026-08-07 | Store owner | No |
| 9 | SaaS affiliate tracking with Stripe | Stack Overflow | 2026-06-15 | SaaS founder | Yes, once |

Checked and left out:

- WordPress.org threads that no longer take replies: https://wordpress.org/support/topic/problems-giving-perplexity-credit-for-the-origin-of-sales/, https://wordpress.org/support/topic/the-source-through-which-the-order-comes-is-incorrectly-categorized/ and https://wordpress.org/support/topic/unassigned-orders/.
- https://community.shopify.com/t/conversion-summary/677385: solved by the asker the next day.
- https://community.shopify.com/t/how-to-know-where-the-visitor-order-came-from/371608: from 2024-11 with one reply; thread 7 covers the same question.
- https://news.ycombinator.com/item?id=44708609: from 2025-07, and Hacker News stops taking comments on old threads.
- Reddit and Indie Hackers could not be opened from the server (blocked for automated readers), so no thread or subreddit rule there was checked. Leads to open in a browser, not verified: https://www.indiehackers.com/post/how-do-you-know-where-your-customers-are-coming-from-23d17b9737, https://www.indiehackers.com/post/first-10-paying-customers-which-channel-actually-delivered-31654753e5 and https://www.indiehackers.com/post/two-tabs-one-question-which-channel-actually-paid-for-itself-DyAdPt63kgvlEw96ML7j. Read each community's rules before adding a draft for it.

## Store owners

### 1. "70% of sales referred by our own site?"

- Thread: https://community.shopify.com/t/614680
- Question: Shopify names the store's own site as the referrer for about 81% of sessions and 70% of sessions that reached checkout. Products are expensive and buyers take up to a month, so the asker wants the site that first sent each buyer.
- Already answered: the referrer is per visit, the "Customers by first source" report, GA4 User Acquisition, saving UTMs on the first visit, a post-purchase survey. Add the order-level route and the checks for the own-site referrer.
- Draft:

> A referrer of your own domain usually means tracking started partway through a visit, so the first page it saw was linked from your own site. Two things to test in a private window: whether analytics waits for your cookie banner (the page where the visitor accepts then becomes the referrer), and whether any part of the journey runs on another domain or subdomain, such as a landing page, quiz or bundle app.
>
> For a month-long decision you want the first visit, not the last, and you can get it per order for free:
>
> 1. Tag every link you control with utm_source, utm_medium and utm_campaign, so the source survives even when the referrer does not.
> 2. On the first page load, save the UTM values, the referrer and the landing page in a first-party cookie, and only if the cookie is empty, so later visits do not overwrite it.
> 3. Copy those values into cart attributes. Shopify copies cart attributes onto the order, so each order carries its first source in the additional details.
> 4. Export orders once a month and sum order value by first source.
>
> Shopify also keeps a first and last visit on each order (customerJourneySummary in the GraphQL Admin API), but only within its own window and only when the buyer used the same browser. With a month between visits, the cookie above plus a "How did you hear about us?" question at checkout will cover more orders than either alone.

### 2. "Is it possible to know if visitor came from IA or google?"

- Thread: https://community.shopify.com/t/is-it-possible-to-know-if-visitor-came-from-ia-or-google/607140
- Question: whether an order came from Google, ChatGPT, a direct visit or a bookmark. No tracking app installed.
- Already answered: a GA4 filter for AI referrers, AI clicks losing their referrer, a custom pixel for the first referrer, past orders cannot be recovered.
- Draft:

> Adding to the answers above, a few details that decide what you can see:
>
> - Some AI assistants send a referrer (chatgpt.com, perplexity.ai, gemini.google.com, copilot.microsoft.com, claude.ai), and ChatGPT adds utm_source=chatgpt.com to many links it shows. Those visits can be told apart from Google.
> - Clicks from Google's AI Overviews and AI Mode arrive from google.com like any other Google search, so they cannot be separated from organic search.
> - A link copied out of an assistant's answer and pasted into the address bar arrives with nothing, and counts as Direct.
>
> So the free setup is: group the AI referrers above into their own channel in your reports, save the first referrer and UTM values into cart attributes so they land on the order, and add one checkout question, "How did you hear about us?", with "ChatGPT or another AI assistant" as an option. The question catches the copied links that no tracking can see. None of this works backwards, so start it now and compare after a month of orders.

### 3. "Shopify Order Attribution Anomaly--need help"

- Thread: https://community.shopify.com/t/shopify-order-attribution-anomaly-need-help/578870
- Question: from December 5, many orders show as direct and their visits start at /cart, while UTMs on ads, SEO, affiliates and email did not change. Shopify support blamed Black Friday traffic. No replies yet.
- Draft:

> Visits that start at /cart are the clue. A normal shopper lands on a product or collection page first, so a session that begins at the cart usually arrived through a link that goes straight there, and those links tend to carry no UTMs. Places to check, starting with anything that changed around December 5:
>
> 1. Cart permalinks or "buy now" links in emails, SMS, ads or influencer posts. A /cart/variant:quantity link with no utm_ values counts as direct.
> 2. Apps that send people to the cart from another domain or an embedded widget: upsell, bundle, quiz, landing page or buy button apps.
> 3. A theme or checkout change on that date, and the cookie banner: if tracking only starts after consent, the first tracked page can be the cart.
> 4. Abandoned cart emails. The recovery link opens the cart, and if your email tool does not add UTMs to it, the order looks direct.
>
> To find which one it is, filter the direct orders since December 5 and open a few: the order's conversion details show the first and last visit. Then place a test order through each suspect link in a private window and see what the order shows. Adding utm_source and utm_medium to every cart link fixes most of these, but only for new orders.

### 4. "How to fix Shopify conversion tracking issues with Meta ads"

- Thread: https://community.shopify.com/t/how-to-fix-shopify-conversion-tracking-issues-with-meta-ads/568438
- Question: Meta reports sales that Shopify labels Unknown or Direct, after UTMs were rewritten and Meta reconnected.
- Already answered: Unknown can be reclassified from raw UTM values, Direct cannot be recovered, the two use different time windows.
- Draft:

> The two numbers will never match, because they count different things. Meta counts a purchase after a click within its click window, and by default after an ad view too, even if the buyer came back days later from search or a bookmark. Shopify credits the visit before the order. A buyer who saw your ad on Monday and typed your address on Thursday is a Meta purchase and a Shopify direct order at the same time.
>
> What helps on the Shopify side:
>
> 1. Put the UTMs in the ad's URL parameters field rather than editing each link, using Meta's dynamic values: `utm_source=facebook&utm_medium=paid_social&utm_campaign={{campaign.name}}&utm_content={{ad.name}}`. Check one live ad by clicking it and looking at the address bar.
> 2. Instagram and Facebook open links in their own browser, and a buyer who later finishes in Safari or Chrome starts a new, untagged visit. Read a first-touch or last non-direct view, not last click, before judging the ads.
> 3. Compare on click-through only. In Ads Manager, switch the comparison to 7-day click with no view-through; that number is the one Shopify can come close to.
>
> If the click-only Meta number is still far above Shopify's Meta orders, test one ad link end to end in a private window and check the order details for the UTM values.

### 5. "Report showing First Attribution by Customer order number with Sales Value"

- Thread: https://community.shopify.com/t/report-showing-first-atrribution-by-customer-order-number-with-sales-value/411276
- Question: buyers usually find the store through Google Ads, come back direct and buy. The asker wants each order's first source with its value.
- Already answered: the "Sales by first marketing channel" report on some plans, an API field, a reporting app.
- Draft:

> If your plan does not have the first-channel report, the data is still on each order. In the GraphQL Admin API, every order has customerJourneySummary, with firstVisit and lastVisit, and each visit has its source, referrerUrl, landingPage and utmParameters. A small script or a free GraphQL client can pull, for each order: order name, total, firstVisit.source and firstVisit.utmParameters.campaign. Paste that into a sheet and pivot on the source.
>
> Two limits to know: the first visit only exists when the buyer used the same browser and came back within Shopify's window, and orders with no web visit (draft, POS, some subscription renewals) have none. For Google Ads, also make sure auto-tagging is on and a tracking template adds utm_source=google&utm_medium=cpc&utm_campaign={campaignid}, so the first visit is labeled even when the gclid is dropped.
>
> If you want this without the API, save the first visit's UTM values in a cookie and copy them into cart attributes; they then appear on each order and in the order export.

### 6. "Blog article conversions?"

- Thread: https://community.shopify.com/t/blog-article-conversions/411171
- Question: how many sales the blog articles produce. The sessions by landing page report only shows whether visitors reached checkout, and ShopifyQL attempts failed.
- Already answered: look in the app store, set up GA4.
- Draft:

> Landing page is the right idea; you just need it on the order rather than on the session. A blog reader often buys on a later visit, so the session report misses most of the sales a post leads to.
>
> Free way to get it:
>
> 1. On the first page load, save the landing page path in a first-party cookie, and only if the cookie is empty.
> 2. Copy it into a cart attribute such as first_landing_page. Shopify copies cart attributes onto the order, so it appears in the order's additional details and in the API.
> 3. Each month, export orders and sum the totals where first_landing_page starts with /blogs/.
>
> Shopify also stores a first visit with a landingPage on each order (customerJourneySummary in the GraphQL Admin API), which works for past orders as long as the buyer used one browser.
>
> When you read the result, compare sales per reader, not sales per post. A post with a few hundred readers and three orders is worth more than one with ten thousand readers and four. And do not tag your internal blog-to-product links with UTMs: that overwrites the real source of the visit.

### 7. "Tracking Issues: Sales Misattributed as 'Direct'"

- Thread: https://community.shopify.com/t/tracking-issues-sales-misattributed-as-direct/369537
- Question: most sales showed as direct despite UTMs and a verified Meta pixel. The asker later found a custom checkout was the cause and now averages ad dashboards, GA4 and Shopify.
- Draft:

> Good find on the checkout. For anyone landing here with the same problem, a test that finds the cause in ten minutes:
>
> 1. Open a private window and visit the store through a tagged link, for example `?utm_source=test&utm_medium=email&utm_campaign=direct-check`.
> 2. Check that the tags are still in the address bar after the page loads. If a redirect removed them, fix that first.
> 3. Add to cart and place a test order through each checkout you use (Shopify checkout, any third-party checkout, express buttons).
> 4. Open each order and look at the conversion details. The checkout whose order says direct is the one dropping the source.
>
> On averaging the three sources: they count different things (ad platforms include view-through and their own windows, Shopify credits the visit before the order), so an average is not more accurate than any of them. Pick one as the record for spend decisions, usually the one that sees your orders, and use the ad dashboards to compare ads with each other.

### 8. "Orders Atrributed as Unknown"

- Thread: https://wordpress.org/support/topic/orders-atrributed-as-unknown/
- Question: recent orders show origin Unknown. Support found a fatal error in a side cart plugin and outdated theme templates, suggested a conflict test, and marked it resolved with no reply from the asker.
- Draft:

> In case it helps the next person with Unknown orders: Unknown means no attribution data was saved on the order, and WooCommerce does not fill it in later, so only new orders improve. The usual causes, quickest checks first:
>
> 1. Caching or optimization plugins that delay, combine or minify scripts. On the checkout page, the sourcebuster and order-attribution scripts must load normally; exclude both from delay and combine.
> 2. Custom or outdated checkout templates. View the checkout page source and look for a filled field named wc_order_attribution_source_type inside the form.
> 3. Side carts, express buttons and other gateways that create the order themselves. If only orders paid one way are Unknown, that path is not sending the values; update it.
> 4. The cookie banner. With WP Consent API, WooCommerce only tracks visitors who accept marketing cookies, so declined visitors are Unknown by design.
>
> To test, open a private window, visit through a link like `?utm_source=test&utm_medium=email`, accept the banner and place an order with each payment method. The ones that come out Unknown point to the cause.

## SaaS founders

### 9. "SaaS affiliate tracking with Stripe: build custom attribution or use a platform?"

- Thread: https://stackoverflow.com/questions/79959124/saas-affiliate-tracking-with-stripe-build-custom-attribution-or-use-a-platform
- Question: link a referral to a Stripe customer, keep it when people sign up on one device and pay on another, use Stripe metadata and webhooks, and avoid duplicates. Build or buy.
- Already answered: use the invoice.paid event, use Stripe Connect.
- Link: https://virling.com/blog/cross-device-attribution (the cross-device part in more depth)
- Draft:

> The build is smaller than it looks if you attach the referral to your own user record, not only to a browser cookie.
>
> 1. **Capture**: on landing, read `?ref=` (or utm_source) and store it in a first-party cookie. Do not overwrite an existing value unless you want last-click rules.
> 2. **Persist at signup**: when the account is created, copy the cookie value into your users table (`referred_by`, `referred_at`). This is what solves cross-device: once it is on the account, the device that pays does not matter. A visitor who never signs up on the referred device cannot be linked without fingerprinting, and that is acceptable to lose.
> 3. **Create the Stripe customer yourself** with `metadata: { referred_by }`, then pass `customer` to Checkout. Also set `subscription_data.metadata` so the subscription carries it.
> 4. **Credit on `invoice.paid`**: read the referral from the customer or subscription metadata (or your own users table via the customer ID) and write one commission row per invoice.
> 5. **Duplicates**: Stripe can deliver the same event more than once. Store `event.id` with a unique constraint and make the commission row unique on the invoice ID.
> 6. **Refunds**: handle `charge.refunded` and reverse or reduce the matching commission row, before payouts if you hold commissions for a period.
>
> Build it yourself if one rule (first or last referral, a fixed window) covers your program; buy a platform if you need affiliate signup, payouts and tax forms, which are most of the work.
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that credits Stripe payments to the visit that brought the buyer; it does not handle affiliate payouts. The cross-device limits in step 2 are covered in more depth here: https://virling.com/blog/cross-device-attribution
