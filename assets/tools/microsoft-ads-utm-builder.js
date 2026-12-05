const f = document.getElementById("msads"), msg = document.getElementById("msads-msg"), suffixOut = document.getElementById("msads-suffix"), templateOut = document.getElementById("msads-template"), previewOut = document.getElementById("msads-preview"), copies = document.querySelectorAll("[data-copy]");
const EX = { Campaign: "brand-search", CampaignId: "2410012280", AdGroup: "pricing", AdGroupId: "1234567890", AdId: "9876543210", "keyword:none": "analytics", QueryString: "analytics", TargetId: "kwd-5678901234", OrderItemId: "5678901234", MatchType: "e", BidMatchType: "be", Network: "o", Device: "m", loc_physical_ms: "1234" };
const FIT = { utm_campaign: ["Campaign", "CampaignId"], utm_content: ["AdGroup", "AdGroupId", "AdId"], utm_term: ["keyword:none", "QueryString", "TargetId", "OrderItemId"] };
const PAID = ["cpc", "ppc", "paid", "paidsearch", "paid_social", "paidsocial"];
const clean = (v) => v.trim().toLowerCase().replace(/\s+/g, "-");
const read = () => {
  const raw = f.url.value.trim(), source = clean(f.source.value), medium = clean(f.medium.value);
  let u;
  try { u = new URL(raw); } catch { u = null; }
  if (!u || !/^https?:$/.test(u.protocol) || !u.hostname.includes(".")) return { err: "Fill in a full final URL, starting with https://" };
  if (/[{}]/.test(raw)) return { err: "Remove the { } parameters from the final URL. The builder adds them to the suffix." };
  if (raw.length > 2048) return { err: "The final URL is too long. Microsoft allows 2,048 characters." };
  if (!source) return { err: "Fill in a source, such as bing." };
  if (!medium) return { err: "Fill in a medium, such as cpc." };
  if (!/^[a-z0-9_-]+$/.test(source + medium)) return { err: "Use only letters, numbers, hyphens and underscores in the source and medium." };
  const left = new Set([...f.querySelectorAll("[name=up]:checked")].map((b) => b.value)), tags = [["utm_source", source], ["utm_medium", medium]];
  for (const [tag, list] of Object.entries(FIT)) {
    const p = list.find((x) => left.has(x));
    if (p) { tags.push([tag, `{${p}}`]); left.delete(p); }
  }
  for (const p of left) tags.push([p.split(":")[0].toLowerCase(), `{${p}}`]);
  const suffix = tags.map((t) => t.join("=")).join("&");
  const base = new URL(u);
  base.hash = "";
  const href = base.href.replace(/[?#]+$/, "");
  const preview = href + (href.includes("?") ? "&" : "?") + suffix.replace(/\{([\w:]+)\}/g, (_, k) => EX[k]) + u.hash;
  const twice = [...tags.map((t) => t[0]), "msclkid"].filter((k) => u.searchParams.has(k)), notes = [];
  if (twice.length) notes.push(`Your final URL already has ${twice.join(", ")}. Remove ${twice.length > 1 ? "them" : "it"} from the final URL so nothing is sent twice.`);
  if (u.hash) notes.push("Your final URL has a # part. Tags after a # are not read, so test the ad URL before you rely on it.");
  if (!tags.some((t) => t[0] === "utm_campaign")) notes.push("No campaign is ticked, so there is no utm_campaign to group revenue by.");
  if (!PAID.includes(medium)) notes.push("Virling does not count this medium as Paid. Use cpc for search ads.");
  return { suffix, preview, notes };
};
const build = () => {
  const r = read();
  msg.textContent = r.err || r.notes.join(" ");
  suffixOut.textContent = r.err ? "" : r.suffix;
  templateOut.textContent = r.err ? "" : "{lpurl}?" + r.suffix;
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
