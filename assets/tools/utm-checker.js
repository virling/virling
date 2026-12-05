const KEYS = ["utm_source", "utm_medium", "utm_campaign", "utm_term", "utm_content", "utm_id", "utm_source_platform", "utm_creative_format", "utm_marketing_tactic"];
const f = document.getElementById("chk"), sum = document.getElementById("chk-sum"), out = document.getElementById("chk-out");
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const dec = (x) => { try { return decodeURIComponent(x.replace(/\+/g, " ")); } catch { return x; } };
const pairs = (q) => q.split("&").filter(Boolean).map((p) => { const i = p.indexOf("="); return i < 0 ? [dec(p), ""] : [dec(p.slice(0, i)), dec(p.slice(i + 1))]; });
const isUtm = ([k]) => /^utm_/i.test(k);
const hyph = (v) => v.trim().toLowerCase().replace(/\s+/g, "-");
const check = (line, site) => {
  let u;
  try { u = new URL(line); } catch { return { where: line, tags: [], issues: ["Not a full URL: start it with https://"] }; }
  const frag = u.hash.slice(1), hashTags = pairs(frag.includes("?") ? frag.slice(frag.indexOf("?") + 1) : frag).filter(isUtm);
  const tags = pairs(u.search.slice(1)).filter(isUtm), issues = [], seen = {};
  if (hashTags.length) issues.push(`Tags after the # are not read: ${hashTags.map(([k]) => k).join(", ")}. Move them before the #`);
  for (const [k, v] of tags) {
    const lk = k.toLowerCase();
    seen[lk] = (seen[lk] || 0) + 1;
    if (k !== lk) issues.push(`Name ${k} has capitals: use ${lk}`);
    if (!KEYS.includes(lk)) issues.push(`${lk} is not a UTM parameter analytics tools read`);
    if (!v.trim()) { if (lk !== "utm_source" && lk !== "utm_medium") issues.push(`${lk} is empty`); continue; }
    if (/[A-Z]/.test(v)) issues.push(`${lk}=${v} has capitals: use ${hyph(v)}`);
    if (/\s/.test(v)) issues.push(`${lk} value "${v}" has a space: use ${hyph(v)}`);
  }
  for (const k in seen) if (seen[k] > 1) issues.push(`${k} appears ${seen[k]} times: keep one`);
  const val = (k) => (tags.find(([x, v]) => x.toLowerCase() === k && v.trim()) || [])[1] || "";
  const src = val("utm_source").trim().toLowerCase(), med = val("utm_medium").trim().toLowerCase();
  if (tags.length) {
    if (!src) issues.push("No utm_source");
    if (!med) issues.push("No utm_medium");
  }
  if (src && (src === site || src === "www." + site || src === site.split(".")[0])) issues.push(`utm_source names your own site: links between your own pages need no tags`);
  else if (src === "internal" || med === "internal") issues.push("Tagged as internal: links between your own pages need no tags");
  return { where: u.host + u.pathname + (frag && !/^utm_/i.test(frag) ? "#" + frag.split(/[?&]/)[0] : ""), tags: tags.concat(hashTags), issues };
};
const run = () => {
  const site = f.site.value.trim().toLowerCase().replace(/^[a-z]+:\/\//, "").replace(/^www\./, "").replace(/[/:].*$/, "");
  const rows = f.links.value.split(/\r?\n/).map((l) => l.trim()).filter(Boolean).map((l) => check(l, site));
  const bad = rows.filter((r) => r.issues.length), n = bad.reduce((a, r) => a + r.issues.length, 0);
  sum.innerHTML = [["Links checked", rows.length], ["Links with problems", bad.length], ["Problems found", n]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  out.innerHTML = `<div class="tr th"><span>Link</span><span>UTM tags</span><span>Result</span></div>` + rows.map((r) => {
    const tags = r.tags.length ? r.tags.map(([k, v]) => `<small>${esc(k)}=${esc(v)}</small>`).join("") : "<small>none</small>";
    const res = r.issues.length ? `<b class="no">${r.issues.length} problem${r.issues.length > 1 ? "s" : ""}</b>` + r.issues.map((i) => `<small>${esc(i)}</small>`).join("") : `<b class="yes">${r.tags.length ? "Looks right" : "No UTM tags"}</b>`;
    return `<div class="tr"><span style="word-break: break-all">${esc(r.where)}</span><span style="word-break: break-all">${tags}</span><span>${res}</span></div>`;
  }).join("");
};
f.addEventListener("input", run);
run();
