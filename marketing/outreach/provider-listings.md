# Payment provider listing requests

Drafts for the founder to send by hand. Nothing here has been sent, submitted or signed up for. Each provider's pages were read on 2026-12-02; check them again before sending.

Facts used: open source under AGPLv3, free to self-host or hosted by us, connects to Stripe, Paddle, Shopify, WooCommerce, Dodo Payments, Polar, Creem and RevenueCat, and the load test on 2026-10-31 (one vCPU and 1 GB of RAM: 100,000 pageviews at 2,829 a second with none failed and a p99 of 34 ms, 157 MB of memory after the ingest, dashboard queries at 0.6 to 7.6 ms median).

## Summary

| Provider | Route | Status |
| --- | --- | --- |
| Stripe | Stripe App review or partner application | Needs a Stripe App; no request |
| Paddle | Partnerships form | Request below |
| Shopify | App Store review | Needs a public Shopify app; no request |
| WooCommerce | Marketplace vendor submission | Needs Woo billing and review; no request |
| Polar | Email | Request below |
| Dodo Payments | Email | Request below |
| Creem | Pull request to the docs | Request below |
| RevenueCat | Official integration form | Needs usage Virling cannot show yet; no request |

## Stripe

- Listed at: https://marketplace.stripe.com (Stripe App Marketplace) and https://stripe.partners/ (Partner Directory, with a Data and analytics category).
- How: the Marketplace takes a Stripe App uploaded with `stripe apps upload` and submitted for review from the Dashboard (https://docs.stripe.com/stripe-apps/publish-app). The Directory takes the form at https://stripe.com/partners/become-a-partner plus the Partner Ecosystem Agreement.
- Requires: the Apps track needs an app that passed Apps review (https://docs.stripe.com/partners/apps); the SaaS platforms track needs Stripe Connect and US$1M a year processed; the Technology track is by invitation only.
- Not drafted: Virling connects with a restricted key and has no Stripe App, so neither listing is open to it until a Stripe App is built and reviewed.

## Paddle

- Listed at: https://www.paddle.com/integrations (a fixed set with no submission link). An app marketplace is announced as coming soon at https://developer.paddle.com/sdks/apps.
- How: the "Get in touch" form at https://paddle.com/partners/integration-partnerships, with partnership type Co-marketing or Other. The app marketplace has its own interest form on https://developer.paddle.com/sdks/apps, for OAuth apps only.
- Requires: no criteria published for the partnerships form. The app marketplace expects an OAuth app that other Paddle sellers install; Virling uses a read-only API key, so it does not fit that one.
- Request (partnerships form, type Co-marketing):

> Virling is an open-source revenue attribution tool (AGPLv3) with a Paddle Billing integration. A seller creates an API key with `transaction.read` and `adjustment.read`, plus `subscription.read` for retention, and Virling joins each completed transaction to the visit that came before it, using `virling_vid` in the transaction's `custom_data`. The seller then sees revenue and revenue per visitor by channel, referrer, campaign and page, with renewals keeping the channel of the first payment and refunds and chargebacks taken off. It runs on the seller's own server for free, or hosted by us.
>
> We would like Virling listed on paddle.com/integrations, and to hear about co-marketing for Paddle sellers.
>
> Setup guide: https://docs.virling.com/payments/paddle
> Integration page: https://virling.com/integrations/paddle
> Source: https://github.com/virling/virling

## Shopify

- Listed at: the Shopify App Store, https://apps.shopify.com.
- How: choose public distribution in the Partner Dashboard, register for the App Store and submit the app for review (https://shopify.dev/docs/apps/launch/distribution).
- Requires: an app built on the GraphQL Admin API that authenticates with OAuth before anything else and never asks for a myshopify.com address, billing through Shopify, and a one-time US$19 registration fee (https://shopify.dev/docs/apps/launch/shopify-app-store/app-store-requirements).
- Not drafted: Virling connects through a merchant's custom app token and has no public Shopify app to submit.

## WooCommerce

- Listed at: the Woo Marketplace, https://woocommerce.com/products/.
- How: apply for a vendor account at https://woocommerce.com/partners/, then Submissions, Submit Product (types Extension, Theme, SaaS, Business Service) (https://developer.woocommerce.com/docs/woo-marketplace/submitting-your-product/).
- Requires: a review of business, code, UX and launch readiness with automated QIT tests, a paid product, and billing through the Woo SaaS Billing API or a Partnership Agreement with a revenue share (https://developer.woocommerce.com/docs/woo-marketplace/monetization-expectations/).
- Not drafted: Virling has no WooCommerce plugin and bills outside Woo, so a listing needs a plugin or a SaaS billing integration and a pricing decision first.

## Polar

- Listed at: https://polar.sh/docs/features/integrations, a table of third-party tools with what each does, how it connects and a link to the vendor's setup guide. Source is `docs/features/integrations.mdx` in https://github.com/polarsource/polar.
- How: email support@polar.sh. Pull requests are not an option: the repo's CONTRIBUTING.md says it does not accept outside contributions, docs included.
- Requires: nothing published. Listed tools are built and maintained by their vendors.
- Request (email to support@polar.sh, subject "Listing request: Virling on the integrations page"):

> Hi Polar team,
>
> Virling is an open-source revenue attribution tool (AGPLv3) that works with Polar. A seller creates an organization access token with `orders:read` and `refunds:read`, plus `subscriptions:read` for retention, and Virling joins each order to the visit that came before it. Checkout links on buy.polar.sh need no code: the Virling script adds `reference_id` with the visitor ID to the link. Checkout sessions pass `virling_vid` in metadata. The seller then sees revenue, renewals, refunds and retention by channel, referrer and page.
>
> Could Virling be added to the third-party integrations table? A row in the style of the others:
>
> Virling | Revenue attribution: which channel, referrer and page brought each order | An organization access token | https://docs.virling.com/payments/polar
>
> Integration page: https://virling.com/integrations/polar
> Source: https://github.com/virling/virling
>
> Thanks,

## Dodo Payments

- Listed at: https://docs.dodopayments.com/integrations/introduction, under Webhook Connectors (Analytics) and Plugins and Extensions. The App Marketplace there lists apps built on Dodo OAuth.
- How: the integrations page says to email support@dodopayments.com with the platform to connect. The App Marketplace needs an OAuth app submitted with "Make public" for review (https://docs.dodopayments.com/developer-resources/build-an-app).
- Requires: nothing published for the integrations list. The App Marketplace needs OAuth with PKCE, signed webhooks and privacy handling; Virling uses an API key, so the email route fits.
- Request (email to support@dodopayments.com, subject "Integration listing: Virling revenue attribution"):

> Hi Dodo Payments team,
>
> Virling is an open-source revenue attribution tool (AGPLv3) that connects to Dodo Payments. A merchant pastes an API key, live or test, and Virling imports payments, refunds, disputes and subscriptions, then joins each payment to the visit that came before it through `metadata.virling_vid`. Static payment links need no code: the Virling script adds `metadata_virling_vid` to the link. Checkout sessions set it in metadata. Merchants see revenue and revenue per visitor by channel, referrer and page, with renewals keeping the channel of the first payment.
>
> We would like Virling listed in the integrations section of your docs, next to the other analytics tools.
>
> Setup guide: https://docs.virling.com/payments/dodo
> Integration page: https://virling.com/integrations/dodo-payments
> Source: https://github.com/virling/virling
>
> Thanks,

## Creem

- Listed at: the Integrations section of https://docs.creem.io (Affonso, Rekomi, Referly, LinkJolt, Refgrow and others). Source is public in https://github.com/armitage-labs/creem, pages in `packages/docs/integrations/<name>.mdx`, menu in `packages/docs/docs.json`.
- How: a pull request adding `packages/docs/integrations/virling.mdx` and a menu entry. Vendors have done this before (#149, #184, #261, #277), and #277 quotes Creem support saying they accept integration guides by pull request.
- Requires: nothing published. Merged pages follow the same outline: overview, how it works, numbered setup steps, what gets tracked, notes, and a link to the vendor's guide. The pull request template asks for Why, What, How and Verification.
- Pull request title: "Add Virling integration guide"
- Request (pull request description; write the page and check it in a local docs build first):

> Why: Virling is an open-source revenue attribution tool (AGPLv3) with a Creem integration that shows sellers which channel brought each payment.
>
> What: adds `integrations/virling.mdx` and its entry in the Integrations menu, in the same shape as the other integration pages.
>
> How: the page covers creating an API key with `transactions:read`, plus `subscriptions:read` for retention and `webhooks:write`, so Virling can add one `checkout.completed` webhook that it verifies with the `creem-signature` header. It then shows how to pass `virling_vid` in checkout metadata, and what is tracked: transactions, refunds and chargebacks, renewals, trials and subscription status, by channel, referrer and page.
>
> Verification: the page and menu entry render in a local docs build. Full guide: https://docs.virling.com/payments/creem. Integration page: https://virling.com/integrations/creem. I work on Virling.

## RevenueCat

- Listed at: the integrations docs, https://www.revenuecat.com/docs/integrations (integrations RevenueCat builds), and the Technology Partner Directory, https://www.revenuecat.com/partners/technology.
- How: the application form at https://revenuecateventfeedback.typeform.com/to/rLcOHASM, linked from https://www.revenuecat.com/docs/integrations/build-an-integration. Webhook integrations like Virling's need no approval to run.
- Requires: at least 10 paying RevenueCat developers (apps over US$2,500 a month) sending production events for at least 60 days, 99% of events answered with a 200, up to five of the largest apps by app ID, and a public setup guide.
- Not drafted: Virling cannot show that usage yet. Apply once 10 qualifying apps have used the webhook for 60 days, with https://docs.virling.com/payments/revenuecat as the setup guide and https://virling.com/integrations/revenuecat as the product page.
