const f = document.getElementById("tt"), msg = document.getElementById("tt-msg"), fullOut = document.getElementById("tt-full"), previewOut = document.getElementById("tt-preview"), copies = document.querySelectorAll("[data-copy]");
const EX = { CAMPAIGN_NAME: "spring-sale", CAMPAIGN_ID: "1700000000000001", AID_NAME: "lookalike-us", AID: "1700000000000002", CID_NAME: "demo-video", CID: "1700000000000003", ADID_V2_NAME: "smart-demo", ADID_V2: "1700000000000004", PLACEMENT: "TikTok" };
const KEY = { CAMPAIGN_ID: "campaign_id", AID: "adgroup_id", CID: "creative_id", ADID_V2_NAME: "ad_name", ADID_V2: "ad_id", PLACEMENT: "placement" };
const FIT = { utm_campaign: ["CAMPAIGN_NAME", "CAMPAIGN_ID"], utm_content: ["CID_NAME", "CID", "ADID_V2_NAME", "ADID_V2"], utm_term: ["AID_NAME", "AID"] };
const PAID = ["cpc", "ppc", "paid", "paidsearch", "paid_social", "paidsocial"];
const clean = (v) => v.trim().toLowerCase().replace(/\s+/g, "-");
const read = () => {
  const raw = f.url.value.trim(), source = clean(f.source.value), medium = clean(f.medium.value);
  let u;
  try { u = new URL(raw); } catch { u = null; }
  if (!u || !/^https?:$/.test(u.protocol) || !u.hostname.includes(".")) return { err: "Fill in a full landing page URL, starting with https://" };
  if (/__[a-z0-9_]+__/i.test(raw)) return { err: "Remove the __ macros from the landing page URL. The builder adds them for you." };
  if (!source) return { err: "Fill in a source, such as tiktok." };
  if (!medium) return { err: "Fill in a medium, such as paid_social." };
  if (![source, medium].every((v) => /^[a-z0-9_-]+$/.test(v))) return { err: "Use only letters, numbers, hyphens and underscores in the source and medium." };
  if (/__/.test(source) || /__/.test(medium)) return { err: "Leave __ macros out of the source and medium. Tick the macro below instead." };
  const left = new Set([...f.querySelectorAll("[name=mc]:checked")].map((b) => b.value)), tags = [["utm_source", source], ["utm_medium", medium]];
  for (const [tag, list] of Object.entries(FIT)) {
    const p = list.find((x) => left.has(x));
    if (p) { tags.push([tag, `__${p}__`, EX[p]]); left.delete(p); }
  }
  for (const p of left) tags.push([KEY[p], `__${p}__`, EX[p]]);
  const base = new URL(u);
  base.hash = "";
  const href = base.href.replace(/[?#]+$/, "");
  const join = (value) => href + (href.includes("?") ? "&" : "?") + tags.map((t) => t[0] + "=" + value(t)).join("&");
  const twice = [...tags.map((t) => t[0]), "ttclid"].filter((k) => u.searchParams.has(k)), notes = [];
  if (twice.length) notes.push(`Your landing page URL already has ${twice.join(", ")}. Remove ${twice.length > 1 ? "them" : "it"} from the URL so nothing is sent twice.`);
  if (u.hash) notes.push("The # part of your URL was left out, because TikTok omits everything after a #.");
  if (!tags.some((t) => t[0] === "utm_campaign")) notes.push("There is no utm_campaign. Tick a campaign macro to see which campaign a click came from.");
  if (!PAID.includes(medium)) notes.push("Virling does not count this medium as Paid. Use paid_social for TikTok ads.");
  return { full: join((t) => t[1]), preview: join((t) => t[2] || t[1]), notes };
};
const build = () => {
  const r = read();
  msg.textContent = r.err || r.notes.join(" ");
  fullOut.textContent = r.err ? "" : r.full;
  previewOut.textContent = r.err ? "" : r.preview;
  copies.forEach((b) => (b.disabled = !!r.err));
};
f.addEventListener("input", build);
f.addEventListener("submit", (e) => e.preventDefault());
copies.forEach((b) => {
  const label = b.textContent;
  b.addEventListener("click", async () => { try { await navigator.clipboard.writeText(document.getElementById(b.dataset.copy).textContent); b.textContent = "Copied"; } catch { b.textContent = "Copy blocked"; } setTimeout(() => (b.textContent = label), 1500); });
});
build();
