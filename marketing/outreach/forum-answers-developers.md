# Forum answers for developers

Drafts for the founder to post by hand. Nothing here has been posted, and no account has been made. Each question was read on 2026-12-02; open it again before answering, check that it still takes answers, and read any newer answers so the draft does not repeat them.

Every answer solves the question without Virling, with code for the asker's stack. Provider details were checked on 2026-12-02 against Stripe's docs (Payment Links URL parameters, custom success page, metadata, pricing table), Shopify's docs (Order and CustomerJourneySummary objects, Cart Ajax API, cart permalinks, tagsAdd), the WooCommerce source and docs (Order Attribution, HPOS recipe book) and Google's help pages (GA4 unwanted referrals, Google Ads gtag conversions and offline import). Run each snippet once in test mode before posting.

Virling is named at most once per answer, as "I work on", with one link. Facts used if Virling comes up: open source under AGPLv3, free to self-host or hosted by us, connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, and the load test on 2026-10-31 (one vCPU and 1 GB of RAM: 100,000 pageviews at 2,829 a second with none failed and a p99 of 34 ms, 157 MB of memory after the ingest, dashboard queries at 0.6 to 7.6 ms median).

## Community rules

| Community | Self-promotion rule | What the drafts do |
| --- | --- | --- |
| Stack Overflow | A mention of your own product must disclose the affiliation and fit the question (https://stackoverflow.com/help/promotion) | One disclosed mention and one link where the post answers the same question in more depth; none in answers 5, 7 and 8 |

## Summary

| # | Question | Stack | Asked | State on 2026-12-02 | Virling mention |
| --- | --- | --- | --- | --- | --- |
| 1 | Why does Google Analytics attribute all Success Page completions to Stripe Checkout? | Stripe Checkout, GA | 2021-08-27 | Accepted answer is for Universal Analytics, which no longer runs | Yes, once |
| 2 | Google Tag Manager, are params persisted when redirecting to/from Stripe Checkout? | Stripe Checkout, GTM | 2021-06-09 | Accepted answer describes Universal Analytics sessions | Yes, once |
| 3 | Tracking conversions for Google Ads using Stripe's Checkout Session ID | React, Stripe Checkout | 2025-01-25 | No accepted answer; one answer points to a paid tool | Yes, once |
| 4 | Stripe client_reference_id in Confirmation Page using Payment Links | Stripe Payment Links | 2024-04-28 | No accepted answer | Yes, once |
| 5 | How to track affiliates sales on wordpress without woocommerce | WordPress, payment link | 2024-04-13 | No answers | No |
| 6 | Shopify GraphQL Query to retrieve UTM Parameters from Orders | Shopify GraphQL Admin API | 2021-11-25 | No accepted answer; the answer uses a field now deprecated | Yes, once |
| 7 | How can I tag new orders in Shopify with UTM campaign value | Shopify theme, webhooks | 2020-02-13 | No accepted answer | No |
| 8 | Shopify URL to add multiple items with discount code and utm parameters | Shopify cart permalinks | 2023-03-10 | No accepted answer; the answer says UTMs cannot be kept | No |
| 9 | Adding UTM parameters to Woocommerce order information | WooCommerce | 2020-07-06 | No accepted answer; the answer writes post meta, which HPOS stores do not read | Yes, once |

Checked and left out:

- Paddle: no open Stack Overflow question about passing a traffic source to Paddle was found. https://stackoverflow.com/questions/79427675 (customData in Paddle.Checkout.open) already has a correct accepted answer.
- https://stackoverflow.com/questions/66402991 (Google Ads conversions for a Ghost newsletter): Ghost creates the Stripe Checkout itself, so there is no checkout code to change.
- https://stackoverflow.com/questions/78837844 (UTM values across pages in PHP): about form submissions, not payments.
- https://stackoverflow.com/questions/74109863 (WooCommerce order and cookie consent): about consent records, not the source.
- GitHub Discussions: a search for UTM, Stripe, Paddle and client_reference_id found no open developer question on this topic.

## Stripe

### 1. "Why does Google Analytics attribute all Success Page completions to Stripe Checkout, and how to fix it?"

- Question: https://stackoverflow.com/questions/68946649
- Asker: static site with Stripe Checkout and a goal on success.html; every goal shows checkout.stripe.com as the source.
- Already answered: build the referrer into success_url (accepted), and the Universal Analytics referral exclusion list.
- Link: https://virling.com/blog/stripe-checkout-referral-traffic
- Draft:

> Universal Analytics has stopped processing data, so here is the GA4 version of the fix, plus a way to keep the source on the payment itself.
>
> **1. Stop GA4 crediting Stripe.** Admin > Data collection and modification > Data streams > your web stream > Configure tag settings > Show all > List unwanted referrals, then add a condition "Referral domain contains checkout.stripe.com". GA4 then sends `ignore_referrer=true` on those hits, so the return to success.html no longer shows Stripe as the source.
>
> **2. Keep the source on the payment.** GA only matches visits to goals while its cookie survives. To know the source of every paid order, save it on the first visit and send it to Stripe as Checkout Session metadata. On every page:
>
> ```html
> <script>
> (function () {
>   if (/(?:^|; )src=/.test(document.cookie)) return; // keep the first source
>   var p = new URLSearchParams(location.search);
>   var src = {
>     utm_source: p.get('utm_source') || '',
>     utm_medium: p.get('utm_medium') || '',
>     utm_campaign: p.get('utm_campaign') || '',
>     referrer: document.referrer ? new URL(document.referrer).hostname : '',
>     landing: location.pathname
>   };
>   document.cookie = 'src=' + encodeURIComponent(JSON.stringify(src)) +
>     '; path=/; max-age=' + 60 * 60 * 24 * 90 + '; SameSite=Lax';
> })();
> </script>
> ```
>
> On the server that creates the session (Node with Express and cookie-parser here):
>
> ```js
> function sourceMetadata(raw) {
>   let src = {};
>   try { src = JSON.parse(raw || '{}'); } catch (e) {}
>   const out = {};
>   for (const k of ['utm_source', 'utm_medium', 'utm_campaign', 'referrer', 'landing']) {
>     if (src[k]) out[k] = String(src[k]).slice(0, 500); // Stripe allows 500 characters per value
>   }
>   return out;
> }
>
> app.post('/create-checkout-session', async (req, res) => {
>   const session = await stripe.checkout.sessions.create({
>     mode: 'payment',
>     line_items: [{ price: 'price_123', quantity: 1 }],
>     success_url: 'https://example.com/success.html?session_id={CHECKOUT_SESSION_ID}',
>     cancel_url: 'https://example.com/',
>     metadata: sourceMetadata(req.cookies.src),
>   });
>   res.redirect(303, session.url);
> });
> ```
>
> Then read it when Stripe confirms the payment:
>
> ```js
> app.post('/webhook', express.raw({ type: 'application/json' }), (req, res) => {
>   const event = stripe.webhooks.constructEvent(
>     req.body, req.headers['stripe-signature'], process.env.STRIPE_WEBHOOK_SECRET);
>   if (event.type === 'checkout.session.completed') {
>     const s = event.data.object;
>     console.log(s.id, s.amount_total, s.currency, s.metadata.utm_source, s.metadata.referrer);
>   }
>   res.sendStatus(200);
> });
> ```
>
> Metadata stays on the Checkout Session only. For subscriptions, also pass the same object as `subscription_data.metadata` so renewals carry it.
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that credits each Stripe payment to the visit before it. This post covers the checkout.stripe.com referral in more depth: https://virling.com/blog/stripe-checkout-referral-traffic

### 2. "Google Tag Manager, are params persisted when redirecting to/from Stripe Checkout?"

- Question: https://stackoverflow.com/questions/67899822
- Asker: an app that gets UTM parameters, sends buyers to Stripe Checkout and back, and wants to know whether the UTMs survive and how to see them.
- Already answered: GTM persists nothing; Universal Analytics joins hits into sessions on its server (accepted, 2021).
- Link: https://virling.com/blog/stripe-checkout-utm-parameters
- Draft:

> An update for GA4, and for the second part of the question.
>
> GA4 still reads the UTMs from the landing page and keeps them on the session, so nothing has to be carried through Stripe for GA4's own reports. Two things break it: the return from checkout.stripe.com shows up as a referral (add checkout.stripe.com under Admin > Data streams > your stream > Configure tag settings > List unwanted referrals), and a buyer who pays in a later session shows that session's source in session reports.
>
> GTM cannot show you "the UTMs currently applied", because it does not store them. If you want them, store them yourself. A Custom HTML tag on All Pages:
>
> ```html
> <script>
> (function () {
>   var p = new URLSearchParams(location.search);
>   if (!p.get('utm_source')) return; // keep the last tagged visit
>   var v = ['utm_source', 'utm_medium', 'utm_campaign', 'utm_term', 'utm_content']
>     .map(function (k) { return k + '=' + encodeURIComponent(p.get(k) || ''); }).join('&');
>   document.cookie = 'utm=' + encodeURIComponent(v) + '; path=/; max-age=7776000; SameSite=Lax';
> })();
> </script>
> ```
>
> A "1st Party Cookie" variable named `utm` then shows the value in Preview mode. Because it is a first-party cookie, your server also receives it, so you can put it on the payment when you create the Checkout Session (Python with Flask shown):
>
> ```python
> from urllib.parse import parse_qsl, unquote
>
> utm = dict(parse_qsl(unquote(request.cookies.get("utm", ""))))
> session = stripe.checkout.Session.create(
>     mode="payment",
>     line_items=[{"price": "price_123", "quantity": 1}],
>     success_url="https://example.com/thanks?session_id={CHECKOUT_SESSION_ID}",
>     cancel_url="https://example.com/pricing",
>     metadata={k: v[:500] for k, v in utm.items()},
> )
> ```
>
> Every `checkout.session.completed` webhook then carries the UTMs in `metadata`, whatever GA saw.
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that does this join for Stripe payments. More on passing UTMs to Checkout: https://virling.com/blog/stripe-checkout-utm-parameters

### 3. "Tracking conversions for Google Ads using Stripe's Checkout Session ID"

- Question: https://stackoverflow.com/questions/79386421
- Asker: React app; on return from Stripe Checkout it reads `session_id` from the URL, removes it and fires a gtag purchase event. Is this safe?
- Already answered: one answer pointing to a paid tracking service.
- Link: https://virling.com/blog/google-ads-revenue-tracking
- Draft:

> The approach is reasonable, with three changes.
>
> 1. **Check the session is paid.** Anyone can open the success URL with any `session_id`. Ask your server, and send the real value:
>
> ```js
> // server (Express)
> app.get('/api/checkout-session', async (req, res) => {
>   const s = await stripe.checkout.sessions.retrieve(req.query.id);
>   res.json({ payment_status: s.payment_status, amount_total: s.amount_total, currency: s.currency });
> });
> ```
>
> ```jsx
> // client
> useEffect(() => {
>   const id = searchParams.get('session_id');
>   if (!id) return;
>   const next = new URLSearchParams(searchParams);
>   next.delete('session_id');
>   setSearchParams(next, { replace: true });
>   fetch(`/api/checkout-session?id=${encodeURIComponent(id)}`)
>     .then((r) => r.json())
>     .then((s) => {
>       if (s.payment_status !== 'paid' || !window.gtag) return;
>       window.gtag('event', 'conversion', {
>         send_to: 'AW-CONVERSION_ID/CONVERSION_LABEL',
>         value: s.amount_total / 100, // for zero-decimal currencies such as JPY, do not divide
>         currency: s.currency.toUpperCase(),
>         transaction_id: id,
>       });
>     });
> }, []);
> ```
>
> 2. **Use the Google Ads conversion event.** For the AW- tag the event is `conversion` with `send_to`, and `transaction_id` lets Google Ads drop duplicates when the page is reloaded.
>
> 3. **Keep the click ID on the payment.** The browser event is lost when the buyer closes the tab before the redirect, blocks the tag, or pays days later on another visit. Save `gclid` on landing and put it on the Checkout Session, so each payment in Stripe has it:
>
> ```js
> // on landing
> const gclid = new URLSearchParams(location.search).get('gclid');
> if (gclid) localStorage.setItem('gclid', gclid);
>
> // when creating the session: send localStorage.getItem('gclid') to your server, then
> const session = await stripe.checkout.sessions.create({
>   mode: 'payment',
>   line_items: [{ price: 'price_123', quantity: 1 }],
>   success_url: `${FRONTEND_URL}/app/done?session_id={CHECKOUT_SESSION_ID}`,
>   metadata: gclid ? { gclid } : {},
> });
> ```
>
> With the GCLID stored per payment you can import the payments Google missed as offline click conversions. Google now points new offline imports to Data Manager in Google Ads, which can read a Google Sheet on a schedule; the Google Ads API upload route is closed to new projects since June 2026.
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that credits Stripe payments to the ad click or other visit before them. More on Google Ads and revenue: https://virling.com/blog/google-ads-revenue-tracking

### 4. "Stripe client_reference_id in Confirmation Page (after payment) using Payment Links possible?"

- Question: https://stackoverflow.com/questions/78397529
- Asker: passes `client_reference_id` on a Payment Link and wants it back on the confirmation page.
- Already answered: UTM codes come back on the redirect URL, client_reference_id does not; read it from the webhook.
- Link: https://virling.com/blog/stripe-payment-links-utm-tracking
- Draft:

> You understood it correctly, and there is a shorter route than the webhook when you only need it on the page.
>
> In the Payment Link's After payment settings, redirect customers to your own page and add the session ID template to the URL:
>
> ```
> https://example.com/thanks?session_id={CHECKOUT_SESSION_ID}
> ```
>
> Stripe fills in the ID after payment. On that page, fetch the session with your secret key (PHP shown):
>
> ```php
> $stripe = new \Stripe\StripeClient(getenv('STRIPE_SECRET_KEY'));
> $session = $stripe->checkout->sessions->retrieve($_GET['session_id'] ?? '');
> if ($session->payment_status === 'paid') {
>     $ref = $session->client_reference_id; // your own session value
> }
> ```
>
> Notes from the Payment Links docs:
>
> - `client_reference_id` takes letters, digits, dashes and underscores, up to 200 characters. Anything else is dropped silently, so a value with dots or `@` never arrives.
> - `utm_source`, `utm_medium`, `utm_campaign`, `utm_term` and `utm_content` (same characters, up to 150) are added to your redirect URL, which is why they reach the page and `client_reference_id` does not.
> - Keep the webhook (`checkout.session.completed`) as the record of the sale. The redirect does not happen if the buyer closes the tab after paying.
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that credits Stripe payments, including Payment Link payments, to the visit before them. More on Payment Links and UTMs: https://virling.com/blog/stripe-payment-links-utm-tracking

### 5. "How to track affiliates sales on wordpress without woocommerce/products/carts?"

- Question: https://stackoverflow.com/questions/78321637
- Asker: a WordPress landing page with a button to a third-party payment link; wants free affiliate links and to know which affiliate sent each paid client.
- Already answered: nothing.
- Draft:

> The payment provider is the only place that knows a payment happened, so the affiliate code has to travel with the buyer into the payment link. That works if your provider accepts a pass-through value on the link. Stripe Payment Links do, with `client_reference_id`; check your provider's docs for the equivalent.
>
> Give each affiliate a link like `https://example.com/service/?ref=abc`. Then add this to the footer of the site (a footer code plugin, or your theme's footer):
>
> ```html
> <script>
> (function () {
>   var m = document.cookie.match(/(?:^|; )aff_ref=([A-Za-z0-9_-]+)/);
>   var ref = m ? m[1] : null; // first affiliate wins for 30 days
>   if (!ref) {
>     var q = new URLSearchParams(location.search).get('ref');
>     if (q && /^[A-Za-z0-9_-]{1,200}$/.test(q)) {
>       ref = q;
>       document.cookie = 'aff_ref=' + ref + '; path=/; max-age=' + 60 * 60 * 24 * 30 + '; SameSite=Lax';
>     }
>   }
>   if (!ref) return;
>   document.querySelectorAll('a[href^="https://buy.stripe.com/"]').forEach(function (a) {
>     var u = new URL(a.href);
>     u.searchParams.set('client_reference_id', ref);
>     a.href = u.toString();
>   });
> })();
> </script>
> ```
>
> It runs in the browser, so it keeps working with page caching. Every payment's Checkout Session then carries the affiliate code as `client_reference_id`, in the Dashboard, the API and the `checkout.session.completed` webhook, which you can save to a table of affiliate sales.
>
> Showing affiliates their own numbers is the part that grows: logins, payout tracking and refunds. For a few affiliates, a monthly export filtered by `client_reference_id` is enough. Past that, an affiliate plugin or service that reads your provider's webhooks saves you building it.

## Shopify

### 6. "Shopify GraphQL Query to retrieve UTM Parameters from Orders"

- Question: https://stackoverflow.com/questions/70107150
- Asker: `customerJourney` returns null on every order.
- Already answered: only the last 60 days of orders are readable; reverse the order.
- Link: https://virling.com/blog/shopify-utm-tracking
- Draft:

> Two updates to the answer above.
>
> `Order.customerJourney` is deprecated. Use `customerJourneySummary`, which gives the first and last visit directly:
>
> ```graphql
> query {
>   orders(first: 10, reverse: true) {
>     nodes {
>       name
>       customerJourneySummary {
>         ready
>         daysToConversion
>         firstVisit {
>           source
>           referrerUrl
>           landingPage
>           utmParameters { source medium campaign content term }
>         }
>         lastVisit {
>           source
>           referrerUrl
>           landingPage
>           utmParameters { source medium campaign content term }
>         }
>       }
>     }
>   }
> }
> ```
>
> Why you still get null:
>
> - The `Order` object only returns the last 60 days of orders unless the app also has `read_all_orders` (on top of `read_orders`).
> - `ready` is false while Shopify is still attributing a new order; read it again later.
> - Orders that did not start with an online store visit, such as draft orders or orders created through the API, have no visits.
> - `utmParameters` is null when the landing URL had no UTMs, even if `source` and `referrerUrl` are set.
>
> If you need the UTMs on every order, independent of Shopify's journey, save them as cart attributes from the theme (`POST /cart/update.js` with `{ attributes: { utm_source: ... } }`) and read them back from `customAttributes { key value }` on the order.
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that reads Shopify orders with a read-only key and credits each to the visit before it. Where UTMs show up on Shopify orders and reports: https://virling.com/blog/shopify-utm-tracking

### 7. "How can I tag new orders in Shopify with UTM campaign value"

- Question: https://stackoverflow.com/questions/60211917
- Asker: wants each new order tagged with a UTM value, ideally without editing checkout code.
- Already answered: Shopify stores the landing page and referral code; use an order webhook to tag.
- Draft:

> You do not need checkout code. Save the UTMs as cart attributes in the theme; Shopify carries cart attributes onto the order (they show under Additional details), and a webhook can turn them into tags.
>
> **1. Theme** (theme.liquid, before `</body>`):
>
> ```html
> <script>
> (function () {
>   var p = new URLSearchParams(location.search);
>   var attrs = {};
>   ['utm_source', 'utm_medium', 'utm_campaign'].forEach(function (k) {
>     if (p.get(k)) attrs[k] = p.get(k);
>   });
>   if (!Object.keys(attrs).length) return;
>   fetch(window.Shopify.routes.root + 'cart/update.js', {
>     method: 'POST',
>     headers: { 'Content-Type': 'application/json' },
>     body: JSON.stringify({ attributes: attrs })
>   });
> })();
> </script>
> ```
>
> Prefix a key with two underscores (`__utm_campaign`) if you do not want it shown at checkout; it still appears on the order in the admin.
>
> **2. Tag on `orders/create`** (Node; verify the `X-Shopify-Hmac-Sha256` header first). Cart attributes arrive as `note_attributes`:
>
> ```js
> const order = JSON.parse(rawBody);
> const attr = Object.fromEntries((order.note_attributes || []).map((a) => [a.name, a.value]));
> if (attr.utm_campaign) {
>   await fetch(`https://${shop}/admin/api/2026-10/graphql.json`, {
>     method: 'POST',
>     headers: { 'Content-Type': 'application/json', 'X-Shopify-Access-Token': token },
>     body: JSON.stringify({
>       query: 'mutation($id: ID!, $tags: [String!]!) { tagsAdd(id: $id, tags: $tags) { userErrors { message } } }',
>       variables: { id: order.admin_graphql_api_id, tags: [`utm:${attr.utm_campaign}`] },
>     }),
>   });
> }
> ```
>
> The app needs `write_orders`. If you only want to report on the values, you can skip step 2: the attributes are already on each order and in the GraphQL `customAttributes` field.

### 8. "Shopify URL to add multiple items with discount code and utm parameters"

- Question: https://stackoverflow.com/questions/75693901
- Asker: one URL that adds several variants, applies a discount code, keeps UTM values and lands on /cart, not checkout.
- Already answered: `/discount/CODE?redirect=/cart/add...` for the discount; UTMs are lost in the redirect.
- Draft:

> Cart permalinks can do all three. Shopify's cart permalink docs list `storefront=true` (go to the cart instead of checkout), `discount` and `attributes[...]`:
>
> ```
> https://yourstore.com/cart/VARIANT_ID1:1,VARIANT_ID2:1?storefront=true&discount=SPOT10&attributes[utm_source]=email&attributes[utm_campaign]=spot_email
> ```
>
> The UTMs are lost in the redirect as noted above, but `attributes[...]` values are stored on the cart, so they reach the order and show under Notes on the order details page. That is a sturdier record than the UTM anyway, because it stays with the order however long the buyer waits.
>
> Two checks before you send it: encode the brackets (`attributes%5Butm_campaign%5D=spot_email`) if your email tool rewrites links, and place a test order to confirm the discount shows in the cart and the attributes on the order. If the discount does not stick in your theme, combine it with the `/discount/SPOT10?redirect=` form from the other answer and keep the attributes on the permalink.

## WooCommerce

### 9. "Adding UTM parameters to Woocommerce order information (Meta box)"

- Question: https://stackoverflow.com/questions/62761283
- Asker: wants UTM parameters saved on each order and shown in the order admin.
- Already answered: a cookie plus `add_post_meta` on `woocommerce_checkout_update_order_meta`, and a meta box on `shop_order`.
- Link: https://virling.com/blog/woocommerce-utm-tracking
- Draft:

> This is built in now. Since WooCommerce 8.5, Order Attribution saves the source of each order (WooCommerce > Settings > Advanced > Features > Order Attribution). The order screen shows it in an "Order attribution" box and the Orders list gets an Origin column. The values are order meta, so you can read them in code:
>
> ```php
> $order    = wc_get_order( $order_id );
> $source   = $order->get_meta( '_wc_order_attribution_utm_source' );
> $medium   = $order->get_meta( '_wc_order_attribution_utm_medium' );
> $campaign = $order->get_meta( '_wc_order_attribution_utm_campaign' );
> $type     = $order->get_meta( '_wc_order_attribution_source_type' ); // for example utm, organic, referral or typein
> $referrer = $order->get_meta( '_wc_order_attribution_referrer' );
> ```
>
> If you still need your own field, for example a `gclid` cookie, do not use `add_post_meta` and the `shop_order` screen: with High-Performance Order Storage, orders are not posts. Write through the order object, for both checkouts:
>
> ```php
> function myprefix_add_gclid( $order ) {
>     if ( ! empty( $_COOKIE['gclid'] ) ) {
>         $order->update_meta_data( '_gclid', sanitize_text_field( wp_unslash( $_COOKIE['gclid'] ) ) );
>     }
> }
>
> // Classic checkout: the order is saved right after this hook.
> add_action( 'woocommerce_checkout_create_order', 'myprefix_add_gclid' );
>
> // Block checkout.
> add_action( 'woocommerce_store_api_checkout_update_order_meta', function ( $order ) {
>     myprefix_add_gclid( $order );
>     $order->save();
> } );
>
> // Show it on the order screen.
> add_action( 'woocommerce_admin_order_data_after_billing_address', function ( $order ) {
>     $gclid = $order->get_meta( '_gclid' );
>     if ( $gclid ) {
>         echo '<p><strong>GCLID:</strong> ' . esc_html( $gclid ) . '</p>';
>     }
> } );
> ```
>
> Disclosure: I work on Virling, an open-source (AGPLv3) tool that reads WooCommerce orders with a read-only key and credits each to the visit before it. Where UTMs show up on WooCommerce orders: https://virling.com/blog/woocommerce-utm-tracking
