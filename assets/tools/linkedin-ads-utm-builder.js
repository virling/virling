const f = document.getElementById("li"), msg = document.getElementById("li-msg"), paramsOut = document.getElementById("li-params"), previewOut = document.getElementById("li-preview"), copies = document.querySelectorAll("[data-copy]");
const EX = { "campaign:NAME": "demo-cfo-q4", "campaign:ID": "600000001", "ad_set:NAME": "finance-leads", "ad_set:ID": "200000002", "ad:NAME": "short-video", "ad:ID": "123456789", "account:NAME": "example-co", "account:ID": "500000003" };
const OLD = { campaign: "campaign_group", ad_set: "campaign", ad: "creative", account: "account" };
const FIT = { utm_campaign: ["campaign:NAME", "campaign:ID", "ad_set:NAME", "ad_set:ID"], utm_content: ["ad:NAME", "ad:ID", "ad_set:NAME", "ad_set:ID"] };
const PAID = ["cpc", "ppc", "paid", "paidsearch", "paid_social", "paidsocial"];
const clean = (v) => v.trim().toLowerCase().replace(/\s+/g, "-");
const key = (p) => { const [level, kind] = p.split(":"); return `${f.old.checked ? OLD[level] : level}_${kind.toLowerCase()}`; };
const token = (p) => `{{${key(p).toUpperCase()}}}`;
const read = () => {
  const raw = f.url.value.trim(), source = clean(f.source.value), medium = clean(f.medium.value);
  let u;
  try { u = new URL(raw); } catch { u = null; }
  if (!u || !/^https?:$/.test(u.protocol) || !u.hostname.includes(".")) return { err: "Fill in a full landing page URL, starting with https://" };
  if (/[{}]/.test(raw)) return { err: "Remove the { } parameters from the landing page URL. The builder adds them to the string." };
  if (!source) return { err: "Fill in a source, such as linkedin." };
  if (!medium) return { err: "Fill in a medium, such as paid_social." };
  if (!/^[a-z0-9_-]+$/.test(source + medium)) return { err: "Use only letters, numbers, hyphens and underscores in the source and medium." };
  const left = new Set([...f.querySelectorAll("[name=dp]:checked")].map((b) => b.value)), tags = [["utm_source", source], ["utm_medium", medium]];
  let taken;
  for (const [tag, list] of Object.entries(FIT)) {
    const p = list.find((x) => left.has(x) && x.split(":")[0] !== taken);
    if (p) { tags.push([tag, token(p), EX[p]]); left.delete(p); taken = p.split(":")[0]; }
  }
  for (const p of left) tags.push([key(p), token(p), EX[p]]);
  const params = tags.map((t) => t[0] + "=" + t[1]).join("&");
  const base = new URL(u);
  base.hash = "";
  const href = base.href.replace(/[?#]+$/, "");
  const preview = href + (href.includes("?") ? "&" : "?") + tags.map((t) => t[0] + "=" + (t[2] || t[1])).join("&") + u.hash;
  const twice = [...tags.map((t) => t[0]), "li_fat_id"].filter((k) => u.searchParams.has(k)), notes = [];
  if (twice.length) notes.push(`Your landing page URL already has ${twice.join(", ")}. Remove ${twice.length > 1 ? "them" : "it"} from the URL so nothing is sent twice.`);
  if (u.hash) notes.push("Your landing page URL has a # part. Tags after a # are not read, so test the ad before you rely on it.");
  if (!tags.some((t) => t[0] === "utm_campaign")) notes.push("There is no utm_campaign. Tick a campaign or ad set parameter to see which campaign a click came from.");
  if (!PAID.includes(medium)) notes.push("Virling does not count this medium as Paid. Use paid_social for LinkedIn ads.");
  return { params, preview, notes };
};
const build = () => {
  const r = read();
  f.querySelectorAll("[data-dp]").forEach((s) => {
    const name = key(s.dataset.dp).replace(/_/g, " ").replace(/\bid$/, "ID");
    s.firstChild.data = name[0].toUpperCase() + name.slice(1) + " ";
    s.lastChild.textContent = token(s.dataset.dp);
  });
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
