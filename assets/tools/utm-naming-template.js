const f = document.getElementById("tpl"), out = document.getElementById("tpl-out"), link = document.getElementById("tpl-link"), copy = document.getElementById("tpl-copy"), dl = document.getElementById("tpl-csv");
const slug = (s) => s.trim().toLowerCase().replace(/[\s_]+/g, "-").replace(/[^a-z0-9.-]/g, "").replace(/-+/g, "-").replace(/^-|-$/g, "");
const ROWS = [
  ["Email newsletter", "newsletter", "email", "Email"],
  ["LinkedIn post", "linkedin", "social", "Social"],
  ["X post", "x", "social", "Social"],
  ["Reddit post", "reddit", "social", "Communities"],
  ["Google Ads", "google", "cpc", "Paid"],
  ["LinkedIn Ads", "linkedin", "paidsocial", "Paid"],
  ["Meta ads", "facebook", "paidsocial", "Paid"],
  ["Partner or affiliate", "partner", "referral", "Referral"],
  ["Podcast", "podcast", "podcast", "Referral"],
];
const field = (q) => (q.includes(",") || q.includes('"') ? '"' + q.replace(/"/g, '""') + '"' : q);
let csv = "";
const render = () => {
  const c = [slug(f.campaign.value), slug(f.month.value)].filter(Boolean).join("-");
  const pick = { newsletter: slug(f.newsletter.value) || "newsletter", partner: slug(f.partner.value) || "partner", podcast: slug(f.podcast.value) || "podcast" };
  let base = null;
  try { base = new URL(f.url.value.trim()); } catch {}
  const rows = ROWS.map(([ch, s, m, v]) => {
    const src = pick[s] || s;
    let u = "";
    if (base) { const x = new URL(base); x.searchParams.set("utm_source", src); x.searchParams.set("utm_medium", m); if (c) x.searchParams.set("utm_campaign", c); u = x.href; }
    return [ch, src, m, c, v, u];
  });
  out.innerHTML = rows.map(([ch, s, m, cp, v]) => `<tr><th scope="row">${ch}<span class="dim"> Virling: ${v}</span></th><td><code>${s}</code></td><td><code>${m}</code></td><td><code>${cp}</code></td></tr>`).join("");
  link.textContent = rows[0][5] || "Fill in a full landing page URL to see the links.";
  csv = [["channel", "utm_source", "utm_medium", "utm_campaign", "virling_channel", "link"], ...rows].map((r) => r.map(field).join(",")).join("\n") + "\n";
  dl.href = "data:text/csv;charset=utf-8," + encodeURIComponent(csv);
};
f.addEventListener("input", render);
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(csv); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy as CSV"), 1500); });
render();
