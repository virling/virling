const D = "https://docs.virling.com/", B = "/blog/";
const SITES = {
  html: ["Plain HTML", "track/frameworks#html", "what-is-revenue-attribution", "Paste the tag before <code>&lt;/head&gt;</code> on every page."],
  wordpress: ["WordPress", "track/frameworks#wordpress", "wordpress-revenue-tracking", "Install the Virling plugin: upload the <code>integrations/wordpress/virling</code> folder from the repository to <code>wp-content/plugins/</code>, activate it, and enter your Virling server and site domain in Settings, Virling. Without the plugin, paste the tag before <code>&lt;/head&gt;</code> in <code>header.php</code>."],
  webflow: ["Webflow", "track/frameworks#webflow", "webflow-revenue-tracking", "In Site settings, Custom code, paste the tag into Head code, then publish the site to your domain. Custom code needs a paid site plan."],
  framer: ["Framer", "track/frameworks#framer", "framer-revenue-tracking", "In Site settings, General, Custom code, paste the tag into End of <code>&lt;head&gt;</code> tag, then publish. Custom code only runs on the published site, not in the editor preview."],
  wix: ["Wix", "track/frameworks#wix", "wix-revenue-tracking", "In the dashboard, open Settings, Custom code under Advanced, click Add Custom Code, paste the tag, choose All pages and Load code once, place it in Head, then publish. Custom code needs a premium plan and a connected domain."],
  squarespace: ["Squarespace", "track/frameworks#squarespace", "squarespace-revenue-tracking", "In Settings, Developer tools, Code injection (Settings, Advanced on older menus), paste the tag into Header and save. Code injection needs a plan that includes it."],
  carrd: ["Carrd", "track/frameworks#carrd", "carrd-revenue-tracking", "Add an Embed element, set Type to Code, paste the tag, set Style to Hidden and choose Head, then publish. Embeds need Pro Standard or higher."],
  bubble: ["Bubble", "track/frameworks#bubble", "bubble-revenue-tracking", "In the Settings tab, SEO / metatags, paste the tag into Script/meta tags in header, then deploy the app to live."],
  nextjs: ["Next.js", "track/frameworks#nextjs", "nextjs-stripe-utm-tracking", "Load it once with <code>next/script</code> and <code>strategy=\"afterInteractive\"</code>, in <code>app/layout.tsx</code> (App Router) or <code>pages/_app.tsx</code> (Pages Router). Leave out <code>defer</code>."],
  rails: ["Ruby on Rails", "track/frameworks#ruby-on-rails", "rails-stripe-utm-tracking", "Paste the tag before <code>&lt;/head&gt;</code> in <code>app/views/layouts/application.html.erb</code>. Turbo page visits are counted."],
  laravel: ["Laravel", "track/frameworks#laravel", "laravel-stripe-utm-tracking", "Paste the tag before <code>&lt;/head&gt;</code> in the Blade layout every page extends, usually <code>resources/views/layouts/app.blade.php</code>."],
  django: ["Django", "track/frameworks#html", "django-stripe-utm-tracking", "Paste the tag before <code>&lt;/head&gt;</code> in the base template every page extends."],
};
const SERVER = {
  nextjs: "In a route handler, read <code>req.cookies.get(\"virling_vid\")?.value</code>; in a server action, <code>(await cookies()).get(\"virling_vid\")?.value</code> from <code>next/headers</code>.",
  rails: "In the controller that creates the checkout, read <code>cookies[:virling_vid]</code>.",
  laravel: "In the controller, read <code>$request-&gt;cookie('virling_vid')</code>, and leave <code>virling_vid</code> out of cookie encryption: <code>$middleware-&gt;encryptCookies(except: ['virling_vid'])</code> in <code>bootstrap/app.php</code> on Laravel 11 and later, or <code>$except</code> in <code>EncryptCookies.php</code> before that.",
  django: "In the view that creates the checkout, read <code>request.COOKIES.get('virling_vid')</code>.",
};
const PROVS = {
  stripe: ["Stripe", "stripe", "track-stripe-revenue-by-traffic-source", "In the Stripe Dashboard, open Developers, API keys, Create restricted key, and set Read on Charges, Checkout Sessions, Customers, Events, Invoices, Subscriptions and PaymentIntents. The key starts with <code>rk_live_</code>; secret keys are refused.", "Payment Links on <code>buy.stripe.com</code> need no code: the script adds <code>client_reference_id</code> on click. For a Checkout Session you create, set <code>client_reference_id</code> (or <code>metadata.virling_vid</code>) to the visitor ID; for your own PaymentIntent, set <code>metadata.virling_vid</code>.", "link"],
  paddle: ["Paddle", "paddle", "track-paddle-revenue-by-traffic-source", "In Paddle, open Developer tools, Authentication, and create an API key with <code>transaction.read</code> and <code>adjustment.read</code>, plus <code>subscription.read</code> for retention.", "With Paddle.js, pass <code>customData: { virling_vid: window.virling?.vid?.() }</code> to <code>Paddle.Checkout.open</code>. For transactions you create on your server, set <code>custom_data.virling_vid</code>.", "browser"],
  shopify: ["Shopify", "shopify", "track-shopify-revenue-by-traffic-source", "In your Shopify admin, open Settings, Apps and sales channels, Develop apps, create an app with only the <code>read_orders</code> scope and install it. Paste its Admin API access token (<code>shpat_</code>) and your <code>your-store.myshopify.com</code> address; a custom domain does not work here.", "Add the cart snippet to your theme's <code>theme.liquid</code>, after the Virling tag. It stores the visitor ID as a cart attribute, which Shopify copies onto the order. Headless stores set the cart attribute from their own cart code.", "shop"],
  woocommerce: ["WooCommerce", "woocommerce", "track-woocommerce-revenue-by-traffic-source", "In WordPress, open WooCommerce, Settings, Advanced, REST API, and add a key with Read permission. Paste the consumer key and secret as <code>ck_...:cs_...</code> and your store address. The store must answer over https with pretty permalinks on.", "Add the order snippet to your theme's <code>functions.php</code>, or a snippets plugin. It copies the visitor ID from the cookie onto every new order, in the classic and the block checkout.", "shop"],
  polar: ["Polar", "polar", "polar-utm-tracking", "In your Polar organization settings, create an Organization Access Token with <code>orders:read</code> and <code>refunds:read</code>, plus <code>subscriptions:read</code> for retention. It starts with <code>polar_oat_</code>.", "Checkout links on <code>buy.polar.sh</code> need no code: the script adds <code>reference_id</code>. For a checkout session you create on your server, set <code>metadata.virling_vid</code>.", "link"],
  lemonsqueezy: ["LemonSqueezy", "lemonsqueezy", "track-lemonsqueezy-revenue-by-traffic-source", "In LemonSqueezy, open Settings, API, and create a key. LemonSqueezy keys cannot be made read-only.", "Checkout links on <code>STORE.lemonsqueezy.com</code> need no code: the script adds <code>checkout[custom][virling_vid]</code>. For a checkout you create on your server, set <code>checkout_data.custom.virling_vid</code>.", "link"],
  dodo: ["Dodo Payments", "dodo", "track-dodo-payments-revenue-by-traffic-source", "Create an API key in the Dodo Payments dashboard. Live and test mode keys both work.", "Static payment links on <code>checkout.dodopayments.com/buy/...</code> need no code: the script adds <code>metadata_virling_vid</code> on click. For a checkout session you create on your server, set <code>metadata.virling_vid</code>.", "link"],
  creem: ["Creem", "creem", "track-creem-revenue-by-traffic-source", "In Creem, open Developers, API keys, and create a key with <code>transactions:read</code>, <code>subscriptions:read</code> and <code>webhooks:write</code>, so Virling can add its webhook.", "When you create the checkout on your server, set <code>metadata.virling_vid</code> to the visitor ID.", "server"],
  revenuecat: ["RevenueCat", "revenuecat", "track-revenuecat-revenue-by-traffic-source", "In your RevenueCat project settings, API keys, create a V2 secret key with read access to Project configuration and Customer information, and read and write access to Integrations.", "Set the customer attribute <code>virling_vid</code> before the purchase, from your app with the SDK's <code>setAttributes</code> or from your server. In-app purchases from people who never visited your site stay Unattributed.", "server"],
};
const HOOK = {
  lemonsqueezy: "Virling registers a webhook on each store when you connect. If you self-host, <code>VIRLING_BASE_URL</code> must be a public https address, or LemonSqueezy payments show as Unattributed.",
  creem: "Virling adds a <code>checkout.completed</code> webhook when you connect. If you self-host, Virling must be reachable over https, or Creem payments stay Unattributed.",
  revenuecat: "Virling adds a webhook when you connect, and purchases arrive through it. If you self-host, Virling must be reachable over https, or only the one-time purchases from the first import arrive.",
};
const NOCODE = ["html", "wordpress", "webflow", "framer", "wix", "squarespace", "carrd", "bubble"];
function steps(s, p) {
  const [sn, sd, sb, sh] = SITES[s], [pn, pd, pb, key, vid, kind] = PROVS[p], out = [];
  let tag = sh;
  if (p === "shopify") tag += " Your Shopify theme needs the tag too, for the cart snippet in step 3.";
  if (p === "woocommerce" && s !== "wordpress") tag += " If your store runs on a separate WordPress site, add the tag there too.";
  out.push(["Add the Virling script to your " + sn + " site", "Add your site in Virling and copy the tag from its setup screen. " + tag + " Then open the site: the setup screen updates when the first pageview arrives.", [[sn + " setup docs", D + sd], [sn + " guide", B + sb]]]);
  out.push(["Connect " + pn + " to Virling", key + " In Virling, open your site, Setup, Connect payments, pick " + pn + ", paste the key and click Connect and backfill.", [[pn + " docs", D + "payments/" + pd], [pn + " guide", B + pb]]]);
  let v = vid;
  if (SERVER[s] && kind !== "shop") v += " " + SERVER[s];
  else if (NOCODE.includes(s) && kind === "link") v += " On " + sn + ", use the hosted link as a normal link or button on a page that runs the script.";
  else if (NOCODE.includes(s) && kind === "server") v += " On " + sn + ", run that from a backend or serverless function, since it uses your secret API key.";
  out.push(["Pass the visitor ID into " + pn + " checkout", v + " The <a href=\"/tools/checkout-snippet-generator\">checkout snippet generator</a> has the code.", [["Link checkout to visits", D + "payments/checkout"], [pn + " checkout docs", D + "payments/" + pd + "#" + (p === "lemonsqueezy" ? "checkout-attribution" : "how-a-payment-finds-its-visitor")]]]);
  if (HOOK[p]) out.push(["Check the " + pn + " webhook", HOOK[p], [[pn + " webhook docs", D + "payments/" + pd + "#" + (p === "lemonsqueezy" ? "checkout-attribution" : "the-webhook")]]]);
  out.push(["Make a test payment", "Pay from a page that runs the script, wait for the next sync, and open the payments list. The payment should show a channel instead of Unattributed.", [["Check that it works", D + "payments/checkout#check-that-it-works"], ["Unattributed payments", D + "attribution/unattributed"]]]);
  return out;
}
const list = document.getElementById("steps"), copy = document.getElementById("steps-copy");
let cur = [];
function render() {
  cur = steps(document.getElementById("site").dataset.value, document.getElementById("prov").dataset.value);
  list.innerHTML = cur.map(([t, h, l]) => "<li><b>" + t + ".</b> " + h + "<br><span class=\"fine-note\">" + l.map(([n, u]) => "<a href=\"" + u + "\">" + n + "</a>").join(" &middot; ") + "</span></li>").join("");
}
function plain() {
  const el = document.createElement("div");
  return cur.map(([t, h, l], i) => { el.innerHTML = h; return (i + 1) + ". " + t + ". " + el.textContent + l.map(([n, u]) => "\n   " + n + ": " + new URL(u, location.origin).href).join(""); }).join("\n\n");
}
document.querySelectorAll(".tool-pick").forEach((pk) => {
  const btn = pk.querySelector("button"), menu = pk.querySelector("ul"), items = [...menu.children];
  const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = btn.id + "-" + el.dataset.value); };
  const show = (open) => {
    menu.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
    if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
  };
  const pick = (el) => {
    items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
    btn.dataset.value = el.dataset.value;
    btn.querySelector("span").textContent = el.textContent;
    render();
    show(false);
    btn.focus();
  };
  btn.addEventListener("click", () => show(menu.hidden));
  btn.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
  items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
  menu.addEventListener("keydown", (e) => {
    const at = items.findIndex((i) => i.classList.contains("on"));
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
    else if (e.key === "Escape" || e.key === "Tab") { show(false); btn.focus(); }
  });
  document.addEventListener("click", (e) => { if (!menu.hidden && !pk.contains(e.target)) show(false); });
});
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(plain()); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy checklist"), 1500); });
render();
