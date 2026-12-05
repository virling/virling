const f = document.getElementById("gads"), msg = document.getElementById("gads-msg"), suffixOut = document.getElementById("gads-suffix"), templateOut = document.getElementById("gads-template"), previewOut = document.getElementById("gads-preview"), copies = document.querySelectorAll("[data-copy]");
const EX = { campaignid: "1234567890", adgroupid: "2345678901", creative: "123456789012", assetgroupid: "3456789012", keyword: "analytics", targetid: "kwd-4567890123", placement: "example.org", matchtype: "e", network: "g", device: "m", loc_physical_ms: "1023191" };
const FIT = { utm_content: ["creative", "adgroupid", "assetgroupid"], utm_term: ["keyword", "targetid", "placement"] };
const PAID = ["cpc", "ppc", "paid", "paidsearch", "paid_social", "paidsocial"];
const clean = (v) => v.trim().toLowerCase().replace(/\s+/g, "-");
const read = () => {
  const raw = f.url.value.trim(), campaign = clean(f.campaign.value), medium = clean(f.medium.value);
  const vt = [...f.querySelectorAll("[name=vt]:checked")].map((b) => b.value);
  let u;
  try { u = new URL(raw); } catch { u = null; }
  if (!u || !/^https?:$/.test(u.protocol) || !u.hostname.includes(".")) return { err: "Fill in a full final URL, starting with https://" };
  if (/[{}]/.test(raw)) return { err: "Remove the { } parameters from the final URL. The builder adds them to the suffix." };
  if (/[{}]/.test(campaign + medium)) return { err: "Leave { } out of the campaign name and medium. Tick the parameter below instead." };
  if (!medium) return { err: "Fill in a medium, such as cpc." };
  if (!campaign && !vt.includes("campaignid")) return { err: "Fill in a campaign name, or tick Campaign ID to use the ID instead." };
  let enc;
  try { enc = [campaign, medium].map(encodeURIComponent); } catch { return { err: "The campaign name or medium has a character that cannot go in a URL." }; }
  const left = new Set(vt), tags = [["utm_source", "google"], ["utm_medium", enc[1]], ["utm_campaign", enc[0] || "{campaignid}"]];
  if (!campaign) left.delete("campaignid");
  for (const [tag, list] of Object.entries(FIT)) {
    const p = list.find((x) => left.has(x));
    if (p) { tags.push([tag, `{${p}}`]); left.delete(p); }
  }
  for (const p of left) tags.push([p, `{${p}}`]);
  const suffix = tags.map((t) => t.join("=")).join("&");
  const base = new URL(u);
  base.hash = "";
  const href = base.href.replace(/[?#]+$/, "");
  const preview = href + (href.includes("?") ? "&" : "?") + suffix.replace(/\{(\w+)\}/g, (_, k) => EX[k]) + u.hash;
  const twice = [...tags.map((t) => t[0]), "gclid"].filter((k) => u.searchParams.has(k)), notes = [];
  if (twice.length) notes.push(`Your final URL already has ${twice.join(", ")}. Remove ${twice.length > 1 ? "them" : "it"} from the final URL so nothing is sent twice.`);
  if (u.hash) notes.push("Your final URL has a # part. Tags after a # are not read, so test the ad URL before you rely on it.");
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
