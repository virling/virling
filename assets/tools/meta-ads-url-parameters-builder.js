const f = document.getElementById("mp"), msg = document.getElementById("mp-msg"), paramsOut = document.getElementById("mp-params"), previewOut = document.getElementById("mp-preview"), copies = document.querySelectorAll("[data-copy]");
const EX = { "campaign.id": "120000000000000001", "campaign.name": "spring-sale", "adset.id": "120000000000000002", "adset.name": "lookalike-us", "ad.id": "120000000000000003", "ad.name": "demo-video" };
const FIT = { utm_campaign: ["campaign.id", "campaign.name"], utm_term: ["adset.id", "adset.name"], utm_content: ["ad.id", "ad.name"] };
const PAID = ["cpc", "ppc", "paid", "paidsearch", "paid_social", "paidsocial"];
const clean = (v) => v.trim().toLowerCase().replace(/\s+/g, "-");
const read = () => {
  const raw = f.url.value.trim(), source = clean(f.source.value), medium = clean(f.medium.value);
  if (/[{}]/.test(source + medium)) return { err: "Leave {{ }} parameters out of the source and medium. Tick the parameter below instead." };
  if (!source) return { err: "Fill in a source, such as facebook." };
  if (!medium) return { err: "Fill in a medium, such as paid_social." };
  if (![source, medium].every((v) => /^[a-z0-9_-]+$/.test(v))) return { err: "Use only letters, numbers, hyphens and underscores in the source and medium." };
  let u;
  try { u = new URL(raw); } catch { u = null; }
  if (!u || !/^https?:$/.test(u.protocol) || !u.hostname.includes(".")) return { err: "Fill in a full landing page URL for the preview, starting with https://" };
  if (/[{}]|%7b|%7d/i.test(raw)) return { err: "Remove the {{ }} parameters from the landing page URL. The builder adds them for you." };
  const left = new Set([...f.querySelectorAll("[name=mc]:checked")].map((b) => b.value)), names = [...left].filter((p) => p.endsWith(".name")), tags = [["utm_source", source], ["utm_medium", medium]];
  for (const [tag, list] of Object.entries(FIT)) {
    const p = list.find((x) => left.has(x));
    if (p) { tags.push([tag, `{{${p}}}`, EX[p]]); left.delete(p); }
  }
  for (const p of left) tags.push([p.replace(".", "_"), `{{${p}}}`, EX[p]]);
  const params = tags.map((t) => t[0] + "=" + t[1]).join("&"), base = new URL(u);
  base.hash = "";
  const href = base.href.replace(/[?#]+$/, "");
  const preview = href + (href.includes("?") ? "&" : "?") + tags.map((t) => t[0] + "=" + (t[2] || t[1])).join("&") + u.hash;
  const twice = tags.map((t) => t[0]).filter((k) => u.searchParams.has(k)), notes = [];
  if (twice.length) notes.push(`Your landing page URL already has ${twice.join(", ")}. Remove ${twice.length > 1 ? "them" : "it"} from the URL so nothing is sent twice.`);
  if (!tags.some((t) => t[0] === "utm_campaign")) notes.push("There is no utm_campaign. Tick a campaign parameter to see which campaign a click came from.");
  if (!PAID.includes(medium)) notes.push("Virling does not count this medium as Paid, so ad clicks would land in Social or Referral. Use paid_social for Meta ads.");
  if (names.length) notes.push("Name parameters send the name saved when the ad was first published, even after a rename. Meta's docs do not say how spaces in names are handled, so the id parameters are safer.");
  return { params, preview, notes };
};
const build = () => {
  const r = read();
  msg.textContent = r.err || r.notes.join(" ");
  paramsOut.textContent = r.err ? "" : r.params;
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
