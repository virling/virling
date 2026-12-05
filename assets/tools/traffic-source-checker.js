const PAID = ["cpc", "ppc", "paid", "paidsearch", "paid_social", "paidsocial"], EMAIL = ["email", "newsletter", "e-mail"];
const HOSTS = {
  "AI": ["chatgpt.com", "chat.openai.com", "perplexity.ai", "claude.ai", "gemini.google.com", "copilot.microsoft.com", "chat.deepseek.com"],
  "Organic search": ["google.", "bing.com", "duckduckgo.com", "search.yahoo.", "yahoo.", "ecosia.org", "yandex.", "baidu.com", "search.brave.com", "startpage.com", "kagi.com", "qwant.com"],
  "Communities": ["news.ycombinator.com", "reddit.com", "producthunt.com", "indiehackers.com", "dev.to", "hashnode.com", "hashnode.dev", "lobste.rs"],
  "Social": ["t.co", "x.com", "twitter.com", "facebook.com", "instagram.com", "linkedin.com", "lnkd.in", "youtube.com", "youtu.be", "threads.net", "threads.com", "bsky.app", "mastodon.social", "mastodon.online", "mstdn.social", "pinterest.com", "pin.it", "tiktok.com", "discord.com", "discordapp.com", "discord.gg", "slack.com", "t.me", "telegram.org", "whatsapp.com", "wa.me", "substack.com", "medium.com"],
};
const SOURCES = {
  "AI": ["chatgpt", "openai", "perplexity", "claude", "gemini", "copilot"],
  "Organic search": ["google", "bing", "duckduckgo", "yahoo", "ecosia", "brave", "yandex", "baidu"],
  "Communities": ["hackernews", "hn", "ycombinator", "reddit", "producthunt", "indiehackers", "devto", "hashnode", "lobsters"],
  "Social": ["twitter", "x", "facebook", "fb", "instagram", "ig", "linkedin", "youtube", "threads", "bluesky", "mastodon", "tiktok", "pinterest", "discord", "slack", "telegram", "whatsapp", "substack", "medium"],
};
const ALIAS = { "t.co": "x.com", "twitter.com": "x.com", "lnkd.in": "linkedin.com", "old.reddit.com": "reddit.com", "chat.openai.com": "chatgpt.com", "l.facebook.com": "facebook.com", "threads.net": "threads.com", "l.threads.com": "threads.com", "go.bsky.app": "bsky.app", "pin.it": "pinterest.com", "discordapp.com": "discord.com", "discord.gg": "discord.com", "app.slack.com": "slack.com", "web.telegram.org": "t.me", "web.whatsapp.com": "whatsapp.com", "wa.me": "whatsapp.com" };
const CHECKOUT = ["checkout.stripe.com", "buy.stripe.com", "checkout.dodopayments.com", "test.checkout.dodopayments.com", "buy.polar.sh", "sandbox.polar.sh", "checkout.paddle.com", "buy.paddle.com", "sandbox-checkout.paddle.com", "pay.rev.cat", "accounts.google.com", "appleid.apple.com"];
const f = document.getElementById("src"), sum = document.getElementById("src-sum"), out = document.getElementById("src-out"), warn = document.getElementById("src-warn");
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const bare = (h) => h.replace(/^www\./, "");
const hostIn = (host, list) => { const h = bare(host); return list.some((e) => e.endsWith(".") ? h.startsWith(e) || h.includes("." + e) : h === e || h.endsWith("." + e)); };
const listOf = (host) => Object.keys(HOSTS).find((c) => hostIn(host, HOSTS[c]));
const belongs = (host, d) => { const h = bare(host); return !!d && (h === d || h.endsWith("." + d)); };
const loop = (h, path) => CHECKOUT.includes(h) || h.endsWith(".lemonsqueezy.com") || (h === "polar.sh" && path.startsWith("/checkout")) || ((h === "creem.io" || h === "www.creem.io") && ["/checkout", "/payment", "/test/checkout", "/test/payment"].some((p) => path.startsWith(p))) || (h === "github.com" && (path.startsWith("/login") || path.startsWith("/session")));
const domain = (h) => { const b = bare(h); return ALIAS[b] || (b !== "gemini.google.com" && (b.startsWith("google.") || b.includes(".google.")) ? "google.com" : b); };
const lev = (a, b) => { let p = Array.from({ length: b.length + 1 }, (_, i) => i); for (let i = 1; i <= a.length; i++) { const c = [i]; for (let j = 1; j <= b.length; j++) c[j] = Math.min(p[j] + 1, c[j - 1] + 1, p[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1)); p = c; } return p[b.length]; };
const near = (m) => {
  const n = m.replace(/[\s_.-]+/g, "");
  const hit = PAID.concat(EMAIL).find((k) => k.replace(/[_-]/g, "") === n || (m.length >= 4 && lev(m, k) <= (m.length >= 5 ? 2 : 1)));
  if (hit) return [hit, PAID.includes(hit) ? "Paid" : "Email"];
  if (/^(cpm|cpv|cpa|cpl|display|banner|ads?|sponsored|paid.*|(google|meta|facebook|social|search|linkedin|tiktok)ads)$/.test(n)) return ["cpc or paid", "Paid"];
  if (/mail|newslet/.test(n)) return ["email", "Email"];
  return null;
};
const run = () => {
  const site = f.site.value.trim().toLowerCase().replace(/^[a-z]+:\/\//, "").replace(/^www\./, "").replace(/[/:].*$/, "");
  const raw = f.url.value.trim(), issues = [];
  let u;
  try { u = new URL(/^[a-z]+:\/\//i.test(raw) ? raw : "https://" + raw); } catch { sum.innerHTML = ""; out.innerHTML = ""; warn.innerHTML = `<div class="tr"><span><b class="no">Not a URL</b></span><span>Paste the full landing URL, starting with https://</span><span></span></div>`; return; }
  const q = {}, names = [];
  for (const [k, v] of u.searchParams) { names.push(k); q[k] = v.trim(); }
  const get = (k) => q[k] || null;
  for (const k of names) if (k !== k.toLowerCase() && /^(utm_[a-z_]+|ref)$/i.test(k)) issues.push(`${k} has capitals and is not read: write it as ${k.toLowerCase()}`);
  const hash = u.hash.slice(1);
  if (/(^|[?&])(utm_[a-z_]+|ref)=/i.test(hash)) issues.push("Tags after the # are never read: move them before the #");
  const usrc = get("utm_source"), ref = get("ref"), source = usrc || ref, medium = get("utm_medium");
  for (const [k, v] of [["utm_source", usrc], ["ref", usrc ? null : ref], ["utm_medium", medium]]) if (v && /[A-Z]/.test(v)) issues.push(`${k}=${v} has capitals. Channel rules ignore case, but your reports and other tools may split ${v} from ${v.toLowerCase()}: keep it lowercase`);
  const m = medium && medium.toLowerCase();
  if (m && !PAID.includes(m) && !EMAIL.includes(m)) { const n = near(m); if (n) issues.push(`utm_medium=${medium} is not in the ${n[1]} list, so it does not count as ${n[1]}: use ${n[0]}`); }
  if (medium && !usrc && !ref) issues.push("utm_medium without utm_source: add utm_source so the visit has a named source");
  let rhost = null, rpath = "/", rnote = "";
  const rr = f.ref.value.trim();
  if (rr) {
    try { const r = new URL(/^[a-z]+:\/\//i.test(rr) ? rr : "https://" + rr); rhost = r.hostname.toLowerCase(); rpath = r.pathname; } catch { issues.push("The referrer is not a URL or host, so it is treated as empty"); }
  }
  if (rhost && belongs(rhost, site)) { issues.push(`The referrer ${rhost} is your own site, so it is ignored. If this was the first pageview, the real source was lost before the visit reached your site, for example in a redirect`); rnote = "your own site, ignored"; rhost = null; }
  else if (rhost && loop(rhost, rpath)) { rnote = "a checkout or sign-in page, ignored"; rhost = null; }
  const shost = !rhost && usrc && listOf(usrc.toLowerCase()) ? usrc.toLowerCase() : null;
  const steps = [];
  let channel = null, src = "", rule = "";
  const step = (name, seen, hit) => { steps.push([name, seen, hit]); return hit; };
  if (step("1. utm_medium", medium ? `utm_medium=${medium}` : "none", m && (PAID.includes(m) ? "Paid" : EMAIL.includes(m) ? "Email" : null))) { channel = PAID.includes(m) ? "Paid" : "Email"; src = rhost ? domain(rhost) : source || ""; rule = "utm_medium"; }
  if (!channel) {
    const seen = rhost ? rhost : rnote ? `${bare(f.ref.value.trim().replace(/^[a-z]+:\/\//i, "").replace(/[/:?#].*$/, ""))}: ${rnote}` : "none";
    if (step("2. Referrer host", seen, rhost && (listOf(rhost) || "Referral"))) { channel = listOf(rhost) || "Referral"; src = domain(rhost); rule = "Referrer host"; }
  }
  if (!channel) {
    const key = usrc ? "utm_source" : "ref", s = source && source.toLowerCase();
    const c = s && (Object.keys(SOURCES).find((k) => SOURCES[k].includes(s) || hostIn(s, HOSTS[k])) || "Referral");
    if (step(`3. ${usrc ? "utm_source" : "utm_source or ref"}`, source ? `${key}=${source}` : "none", c)) { channel = c; src = shost ? domain(shost) : source; rule = key; }
  }
  if (!channel && step("4. Other utm_medium", medium ? `utm_medium=${medium}` : "none", medium && "Referral")) { channel = "Referral"; src = ""; rule = "utm_medium with no referrer or source"; }
  if (!channel) { steps.push(["5. In-app browser", "needs the user agent, not checked here", null]); steps.push(["6. Direct", "nothing above matched", "Direct"]); channel = "Direct"; rule = "Direct"; }
  sum.innerHTML = [["Channel", channel], ["Source", src || "none"], ["Rule that matched", rule]].map(([k, x]) => `<div><span class="dim">${k}</span><b style="word-break: break-all">${esc(x)}</b></div>`).join("");
  out.innerHTML = `<div class="tr th"><span>Rule</span><span>What the checker saw</span><span>Result</span></div>` + steps.map(([n, s, h]) => `<div class="tr"><span>${esc(n)}</span><span style="word-break: break-all">${esc(s)}</span><span>${h ? `<b class="yes">${esc(h)}</b>` : "<small>no match</small>"}</span></div>`).join("");
  warn.innerHTML = `<div class="tr th"><span>Problems</span><span></span><span></span></div>` + (issues.length ? issues.map((x) => `<div class="tr"><span><b class="no">Fix</b></span><span style="grid-column: span 2">${esc(x)}</span></div>`).join("") : `<div class="tr"><span><b class="yes">None found</b></span><span style="grid-column: span 2">The tags and referrer look right.</span></div>`);
};
f.addEventListener("input", run);
f.addEventListener("submit", (e) => e.preventDefault());
run();
