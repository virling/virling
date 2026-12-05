const KEYS = ["utm_source", "utm_medium", "utm_campaign", "utm_content", "utm_term", "ref"], MAX = 2000;
const f = document.getElementById("up"), sum = document.getElementById("up-sum"), out = document.getElementById("up-out"), bad = document.getElementById("up-bad"), msg = document.getElementById("up-msg"), copy = document.getElementById("up-copy"), dl = document.getElementById("up-csv");
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const safe = (s) => (/^\s*[=+\-@]/.test(s) ? "'" + s : s);
const cell = (s) => { s = safe(s); return /[",\t\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s; };
const dec = (x) => { try { return decodeURIComponent(x.replace(/\+/g, " ")); } catch { return x; } };
const name = (p) => dec(p.split("=")[0]).trim().toLowerCase();
const drop = (p) => { const k = name(p); return k.startsWith("utm_") || k === "ref"; };
const parse = (url) => {
  if (!/^https?:\/\//i.test(url)) return { issue: "not a full URL, start it with https://" };
  if (/\shttps?:\/\//i.test(url)) return { issue: "more than one link, put each on its own line" };
  try { new URL(url); } catch { return { issue: "not a valid URL, check the address" }; }
  const h = url.indexOf("#"), base = h < 0 ? url : url.slice(0, h), frag = h < 0 ? "" : url.slice(h), q = base.indexOf("?");
  const parts = q < 0 ? [] : base.slice(q + 1).split("&"), vals = {};
  for (const p of parts) { const i = p.indexOf("="), k = name(p), v = i < 0 ? "" : dec(p.slice(i + 1)).trim(); if (v && KEYS.includes(k) && !vals[k]) vals[k] = v; }
  const left = parts.filter((p) => !drop(p)).join("&");
  return { tags: KEYS.map((k) => vals[k] || ""), clean: parts.some(drop) ? base.slice(0, q) + (left ? "?" + left : "") + frag : url };
};
let table = [];
const text = (sep) => table.map((r) => r.map(cell).join(sep)).join("\r\n");
const run = () => {
  const all = f.links.value.replace(/^﻿/, "").split(/\r?\n/).map((l, i) => ({ n: i + 1, url: l.trim() })).filter((l) => l.url), over = all.length - MAX;
  const rows = all.slice(0, MAX).map((l) => ({ ...l, ...parse(l.url) })), good = rows.filter((r) => !r.issue), no = rows.filter((r) => r.issue), tagged = good.filter((r) => r.tags.some(Boolean)).length;
  table = [["url", ...KEYS, "clean_url"], ...good.map((r) => [r.url, ...r.tags, r.clean])];
  msg.textContent = (rows.length ? `${good.length} of ${rows.length} line${rows.length === 1 ? "" : "s"} parsed${no.length ? `, ${no.length} listed below` : ""}.` : "Paste at least one URL.") + (over > 0 ? ` Only the first ${MAX.toLocaleString("en-US")} links are read; ${over.toLocaleString("en-US")} more left out.` : "");
  copy.disabled = dl.disabled = !good.length;
  sum.innerHTML = [["Links parsed", good.length], ["With tags", tagged], ["Not URLs", no.length]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  out.hidden = !good.length;
  out.innerHTML = `<table class="cmp"><thead><tr>${["Line", "Source", "Medium", "Campaign", "Content", "Term", "Ref", "Clean URL"].map((h) => `<th scope="col">${h}</th>`).join("")}</tr></thead><tbody>` + good.map((r) => `<tr><td>${r.n}</td>${[...r.tags, r.clean].map((v) => `<td>${esc(v)}</td>`).join("")}</tr>`).join("") + "</tbody></table>";
  bad.innerHTML = no.length ? `<h3>Lines that are not URLs</h3><ul class="post-list">${no.map((r) => `<li><b>Line ${r.n}</b>: ${esc(r.url)} <span class="dim">(${r.issue})</span></li>`).join("")}</ul>` : "";
};
f.addEventListener("input", run);
f.addEventListener("submit", (e) => e.preventDefault());
copy.addEventListener("click", async () => { try { await navigator.clipboard.writeText(text("\t")); copy.textContent = "Copied"; } catch { copy.textContent = "Copy blocked"; } setTimeout(() => (copy.textContent = "Copy table"), 1500); });
dl.addEventListener("click", () => {
  const a = document.createElement("a"), href = URL.createObjectURL(new Blob(["﻿" + text(",")], { type: "text/csv;charset=utf-8" }));
  a.href = href; a.download = "utm-parameters.csv"; a.click();
  setTimeout(() => URL.revokeObjectURL(href), 1000);
});
run();
