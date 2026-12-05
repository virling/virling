const KEYS = ["utm_source", "utm_medium", "utm_campaign", "utm_content", "utm_term"];
const f = document.getElementById("bulk"), sum = document.getElementById("bulk-sum"), out = document.getElementById("bulk-out"), msg = document.getElementById("bulk-status"), copy = document.getElementById("bulk-copy"), dl = document.getElementById("bulk-csv");
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const cell = (s) => (/[",\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);
const parseCsv = (text) => {
  const rows = [];
  let row = [], v = "", q = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (q) { if (c === '"' && text[i + 1] === '"') { v += '"'; i++; } else if (c === '"') q = false; else v += c; }
    else if (c === '"') q = true;
    else if (c === ",") { row.push(v); v = ""; }
    else if (c === "\n" || c === "\r") { if (c === "\r" && text[i + 1] === "\n") i++; row.push(v); rows.push(row); row = []; v = ""; }
    else v += c;
  }
  row.push(v); rows.push(row);
  return rows.filter((r) => r.some((x) => x.trim()));
};
const clean = (v) => { v = (v || "").trim().replace(/\s+/g, "-"); return f.lower.checked ? v.toLowerCase() : v; };
let links = [];
const run = () => {
  const text = f.links.value.replace(/^\ufeff/, ""), first = (text.split(/\r?\n/).find((l) => l.trim()) || "").toLowerCase();
  const head = first.includes(",") || first.trim() === "url" ? parseCsv(first)[0].map((h) => h.trim().replace(/^utm_/, "")) : null;
  let items;
  if (head && head.includes("url")) {
    items = parseCsv(text).slice(1).map((r) => { const o = {}; head.forEach((h, i) => (o[h] = r[i] || "")); return o; });
  } else items = text.split(/\r?\n/).map((l) => l.trim()).filter(Boolean).map((url) => ({ url }));
  const rows = items.map((o) => {
    const url = (o.url || "").trim();
    let u;
    try { u = new URL(url); if (!/^https?:$/.test(u.protocol)) throw 0; } catch { return { url, tagged: "", issue: "Not a full URL: start it with https://" }; }
    for (const k of KEYS) { const v = clean(o[k.slice(4)]) || clean(f[k].value); if (v) u.searchParams.set(k, v); }
    if (!u.searchParams.get("utm_source")) return { url, tagged: "", issue: "No utm_source: add a source" };
    return { url, tagged: u.href, issue: "" };
  });
  links = rows.filter((r) => r.tagged).map((r) => r.tagged);
  const bad = rows.length - links.length;
  sum.innerHTML = [["Links", rows.length], ["Tagged", links.length], ["Flagged", bad]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  out.innerHTML = `<div class="tr th"><span>Tagged link</span><span>Original</span><span>Result</span></div>` + rows.map((r) =>
    `<div class="tr"><span style="word-break: break-all">${r.tagged ? esc(r.tagged) : "<small>none</small>"}</span><span style="word-break: break-all">${esc(r.url) || "<small>empty</small>"}</span><span>${r.issue ? `<b class="no">Flagged</b><small>${esc(r.issue)}</small>` : `<b class="yes">Tagged</b>`}</span></div>`).join("");
  msg.textContent = rows.length ? `${links.length} of ${rows.length} links tagged${bad ? `, ${bad} flagged above` : ""}.` : "Paste at least one URL.";
  copy.disabled = !links.length;
  const csv = [["url", "tagged_url", "result"]].concat(rows.map((r) => [r.url, r.tagged, r.issue || "tagged"])).map((r) => r.map(cell).join(",")).join("\r\n");
  dl.href = "data:text/csv;charset=utf-8," + encodeURIComponent(csv);
};
f.addEventListener("input", run);
copy.addEventListener("click", async () => { await navigator.clipboard.writeText(links.join("\n")); copy.textContent = "Copied"; setTimeout(() => (copy.textContent = "Copy all links"), 1500); });
run();
