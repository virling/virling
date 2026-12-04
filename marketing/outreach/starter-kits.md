# Open-source SaaS starter kits

Drafts for the founder to post by hand. Nothing here has been sent, posted or opened. Each repo was read through the GitHub API on 2026-12-04 (stars, last commit on the default branch, license, contribution files, issue and discussion settings, and a search of the README and file tree for analytics code); open each repo again before posting.

Post as a contributor offering the work, one repo at a time, and only open a pull request after a maintainer says yes. If a draft gets no answer, do not bump it more than once.

Facts used: open source under AGPLv3, free to self-host or hosted with a 14-day free trial, a script of about 2 KB gzipped that sets one first-party cookie, `virling_vid`, and checkout matching by passing that ID into the payment (`metadata.virling_vid` for Stripe, `custom_data` for Paddle, order `metadata` for Polar, `checkout_data.custom` for Lemon Squeezy).

Links: source https://github.com/virling/virling, signup https://app.virling.com/login, self-host https://virling.com/self-host, checkout docs https://docs.virling.com/payments/checkout, framework guides https://docs.virling.com/track/frameworks.

## Summary

| # | Repo | Stack | Payments | Stars | Last commit | License | Route | Status |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | wasp-lang/open-saas | React, Node, Wasp | Stripe, Paddle, Polar, Lemon Squeezy | 16,536 | 2026-12-03 | MIT | Issue first (CONTRIBUTING) | Send |
| 2 | scosman/CMSaasStarter | SvelteKit, Supabase | Stripe | 2,374 | 2026-03-21 | MIT | Discussion, then PR | Send |
| 3 | thedevdojo/wave | Laravel | Stripe, Paddle | 6,546 | 2026-12-02 | MIT | Discussion (issues off) | Send |
| 4 | apptension/saas-boilerplate | Django, React | Stripe | 3,034 | 2026-11-27 | MIT | Issue (CONTRIBUTING) | Send |
| 5 | dev-xo/remix-saas | Remix | Stripe | 1,451 | 2026-11-28 | MIT | Issue | Send |
| 6 | KolbySisk/next-supabase-stripe-starter | Next.js, Supabase | Stripe | 820 | 2026-04-15 | MIT | Issue | Send |
| 7 | boxyhq/saas-starter-kit | Next.js | Stripe | 4,973 | 2026-05-08 | Apache-2.0 | Discussion (CONTRIBUTING) | Send, low odds |
| 8 | mickasmt/next-saas-stripe-starter | Next.js | Stripe | 3,018 | 2026-09-28 | MIT | Issue | Send, low odds |
| 9 | nextjs/saas-starter | Next.js | Stripe | 16,287 | 2025-12-11 | MIT | Issue | Send last, low odds |
| 10 | ixartz/SaaS-Boilerplate | Next.js | Stripe | 7,501 | 2026-08-21 | MIT | None | Skip |

Checked and left out: vercel/nextjs-subscription-payments is archived; makerkit/nextjs-saas-starter-kit-lite has no billing in its README; bullet-train-co/bullet_train only ships `bullet_train-integrations-stripe` in its Gemfile, and billing could not be confirmed in the open repo.

## 1. wasp-lang/open-saas

- Repo: https://github.com/wasp-lang/open-saas (loads)
- Stars 16,536, last commit 2026-12-03, MIT.
- Payments: `template/app/src/payment` has `stripe`, `paddle`, `polar` and `lemonSqueezy` folders.
- Contributions: CONTRIBUTING.md asks for an issue first, saying how you plan to approach it. No Discussions; Discord for chat. Outside contributors had PRs merged in the last six months.
- Analytics: yes. The template has two analytics providers in `template/app/src/analytics/providers`, and the docs have an analytics guide at `opensaas-sh/blog/src/content/docs/guides/analytics.md`.
- Draft (issue, title "Docs: optional revenue attribution section in the analytics guide"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> Open SaaS already supports Stripe, Paddle, Polar and Lemon Squeezy, so I'd like to offer a short optional section in the analytics guide, docs only: add one script tag (about 2 KB gzipped) to the app head, then pass the visitor ID into the checkout the template creates (Stripe metadata, Paddle custom data, and so on). No change to the template code and no new dependency.
>
> How checkout matching works: https://docs.virling.com/payments/checkout
>
> Would you accept a docs PR like this? Happy to shorten it or drop it if it does not fit the guide.

## 2. scosman/CMSaasStarter

- Repo: https://github.com/scosman/CMSaasStarter (loads; the old CriticalMoments/CMSaasStarter URL redirects here)
- Stars 2,374, last commit 2026-03-21, MIT.
- Payments: Stripe.
- Contributions: no CONTRIBUTING file; Discussions are on (Ideas category). The README has a "Community Extensions" section for reference implementations kept on branches or forks so the main branch stays small. One outside PR merged in 2026.
- Analytics: yes. `analytics_docs.md` is an optional guide with setup steps for two named analytics tools; the README links it.
- Draft (discussion in Ideas, title "Add a revenue attribution section to analytics_docs.md?"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that shows which visits and UTM tags led to each Stripe payment. It can be self-hosted for free or used hosted.
>
> analytics_docs.md already keeps analytics out of the code and in a guide, which suits it well. I'd like to offer a short section there: one script tag (about 2 KB gzipped) in `src/routes/+layout.svelte`, and the visitor ID passed into the Checkout Session as `metadata.virling_vid`. No dependency and no code change for anyone who skips it.
>
> Our SvelteKit write-up shows the approach: https://virling.com/blog/sveltekit-stripe-utm-tracking
>
> Would a PR adding that section be welcome? I'll keep it as short as the existing ones.

## 3. thedevdojo/wave

- Repo: https://github.com/thedevdojo/wave (loads)
- Stars 6,546, last commit 2026-12-02, MIT.
- Payments: Stripe and Paddle (`BILLING_PROVIDER` in `config/wave.php`, default Stripe).
- Contributions: CONTRIBUTING.md asks to discuss feature ideas with the maintainers first. Issues are turned off; Discussions are on (Ideas category).
- Analytics: none found in the README or file tree.
- Draft (discussion in Ideas, title "Optional docs page: revenue by traffic source"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe or Paddle payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> Since Wave already handles billing with either provider, I'd like to offer a short optional docs page or README section: one script tag (about 2 KB gzipped) in the theme layout, and the visitor ID passed into checkout (Stripe metadata or Paddle custom data). Nothing changes for anyone who skips it, and no package is added.
>
> Our Laravel write-ups show the approach: https://virling.com/blog/laravel-stripe-utm-tracking and https://virling.com/blog/laravel-paddle-utm-tracking
>
> Would you be open to that? Happy to fit whatever format the docs use.

## 4. apptension/saas-boilerplate

- Repo: https://github.com/apptension/saas-boilerplate (loads)
- Stars 3,034, last commit 2026-11-27, MIT.
- Payments: Stripe.
- Contributions: CONTRIBUTING.md asks for issues for questions and enhancements; Discussions and a Discord are also open. Outside contributors had PRs merged in the last six months.
- Analytics: yes. `packages/webapp-libs/webapp-core/src/services/analytics` sends events to one analytics tool when its tracking ID is set.
- Draft (issue, title "Docs: optional revenue attribution guide"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> The boilerplate already tracks events like `make-payment`; I'd like to offer a short optional docs page that answers the next question, which channel brought the paying customers: one script tag (about 2 KB gzipped) in the webapp, and the visitor ID passed to the Stripe payment as `metadata.virling_vid` from the Django side. No new dependency and off unless configured.
>
> Our Django write-up shows the approach: https://virling.com/blog/django-stripe-utm-tracking
>
> Would a docs PR like this be welcome? Happy to adjust to your docs structure.

## 5. dev-xo/remix-saas

- Repo: https://github.com/dev-xo/remix-saas (loads)
- Stars 1,451, last commit 2026-11-28, MIT.
- Payments: Stripe (`stripe` in package.json).
- Contributions: no CONTRIBUTING file, no Discussions; issues are open. One outside PR merged in 2026.
- Analytics: none found in the README or file tree.
- Draft (issue, title "Docs: optional section on revenue by traffic source"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> I'd like to offer a short optional section in the docs folder: one script tag (about 2 KB gzipped) in the root route, and the visitor ID passed into the Checkout Session as `metadata.virling_vid`. No dependency is added and `MOCK_SERVICES` is unaffected.
>
> Our Remix write-up shows the approach: https://virling.com/blog/remix-stripe-utm-tracking
>
> Would you take a docs PR like this? Happy to keep it short or drop it if it does not fit.

## 6. KolbySisk/next-supabase-stripe-starter

- Repo: https://github.com/KolbySisk/next-supabase-stripe-starter (loads)
- Stars 820, last commit 2026-04-15, MIT.
- Payments: Stripe.
- Contributions: README says "PRs are always welcome." No CONTRIBUTING file, no Discussions. One outside PR merged in 2026.
- Analytics: none found in the README or file tree.
- Draft (issue, title "Docs: optional revenue attribution section"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> I'd like to offer a short optional README section: one script tag (about 2 KB gzipped) in the root layout, and the visitor ID passed into the Checkout Session as `metadata.virling_vid`. No new dependency, and nothing changes for anyone who skips it.
>
> Our Supabase and Stripe write-up shows the approach: https://virling.com/blog/supabase-stripe-utm-tracking
>
> Would you accept a PR like this? Happy to shorten it to whatever fits the README.

## 7. boxyhq/saas-starter-kit

- Repo: https://github.com/boxyhq/saas-starter-kit (loads)
- Stars 4,973, last commit 2026-05-08, Apache-2.0.
- Payments: Stripe.
- Contributions: CONTRIBUTING.md; the README points to GitHub Issues for contributions and product ideas, and Discussions are on (Ideas category). Only dependency bot PRs were merged in 2026, so expect a slow answer.
- Analytics: none found in the README or file tree.
- Draft (discussion in Ideas, title "Optional docs: revenue by traffic source"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe payment to the visit and UTM tags that brought it. Teams that need data in house can self-host it for free.
>
> I'd like to offer a short optional README section: one script tag (about 2 KB gzipped) in the app layout, and the visitor ID passed into the Checkout Session as `metadata.virling_vid`. No new dependency and nothing changes for anyone who skips it.
>
> Our Next.js write-up shows the approach: https://virling.com/blog/nextjs-stripe-utm-tracking
>
> Would that be welcome? Happy to fit your docs format.

## 8. mickasmt/next-saas-stripe-starter

- Repo: https://github.com/mickasmt/next-saas-stripe-starter (loads)
- Stars 3,018, last commit 2026-09-28, MIT.
- Payments: Stripe. The README also sells a paid Pro version.
- Contributions: no CONTRIBUTING file, no Discussions; issues are open. No PRs merged in 2026, so expect no answer.
- Analytics: none found in the README or file tree.
- Draft (issue, title "Docs: optional revenue attribution section"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> I'd like to offer a short optional section in the docs: one script tag (about 2 KB gzipped) in the root layout, and the visitor ID passed into the Stripe checkout as `metadata.virling_vid`. No new dependency and nothing changes for anyone who skips it.
>
> Our Next.js write-up shows the approach: https://virling.com/blog/nextjs-stripe-utm-tracking
>
> Would you accept a PR like this? Happy to keep it short.

## 9. nextjs/saas-starter

- Repo: https://github.com/nextjs/saas-starter (loads)
- Stars 16,287, last commit 2025-12-11, MIT.
- Payments: Stripe.
- Contributions: no CONTRIBUTING file, no Discussions; issues are open. No PRs merged in 2026 and no commit for a year, so send this one last.
- Analytics: none found in the README or file tree.
- Draft (issue, title "Docs: optional revenue attribution note"):

> Hi! I work on Virling (https://github.com/virling/virling), an open-source analytics tool under AGPLv3 that ties each Stripe payment to the visit and UTM tags that brought it. It can be self-hosted for free or used hosted.
>
> I'd like to offer a short optional README note: one script tag (about 2 KB gzipped) in the root layout, and the visitor ID added to the Checkout Session as `metadata.virling_vid`, leaving the existing `client_reference_id` alone. No new dependency and nothing changes for anyone who skips it.
>
> Our Next.js write-up shows the approach: https://virling.com/blog/nextjs-stripe-utm-tracking
>
> Would you accept a PR like this, or is the README meant to stay as it is?

## 10. ixartz/SaaS-Boilerplate (skip)

- Repo: https://github.com/ixartz/SaaS-Boilerplate (loads)
- Stars 7,501, last commit 2026-08-21, MIT.
- Payments: Stripe.
- Contributions: no CONTRIBUTING file, no Discussions. Every PR merged in 2026 is the maintainer's.
- Analytics: none found in the README or file tree.
- Skip: third-party tools in this repo are paid placements. The README has a Sponsors table with a contact address, and the integrated tools are linked with `utm_medium=sponsorship`. An unpaid integration ask would read as a request for free sponsorship, and we do not pay for placements.
