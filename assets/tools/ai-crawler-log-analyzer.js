const BOTS = [["GPTBot", "OpenAI", "Training"], ["OAI-SearchBot", "OpenAI", "Search"], ["ChatGPT-User", "OpenAI", "Answers"], ["ClaudeBot", "Anthropic", "Training"], ["Claude-SearchBot", "Anthropic", "Search"], ["Claude-User", "Anthropic", "Answers"], ["PerplexityBot", "Perplexity", "Search"], ["Perplexity-User", "Perplexity", "Answers"], ["Google-Extended", "Google", "robots.txt token"], ["Applebot-Extended", "Apple", "robots.txt token"], ["Amazonbot", "Amazon", "Products, may train"], ["Amzn-SearchBot", "Amazon", "Search"], ["Amzn-User", "Amazon", "Answers"], ["meta-externalagent", "Meta", "Training and indexing"], ["meta-webindexer", "Meta", "Search"], ["meta-externalfetcher", "Meta", "Answers"], ["DuckAssistBot", "DuckDuckGo", "Answers"], ["CCBot", "Common Crawl", "Open dataset"], ["Bytespider", "ByteDance", "Not documented"]];
const MAX = 200000, BATCH = 4000, BIG = 300000, BYTES = 50 * 1024 * 1024, TOP = 10, SHOWN = 50;
const MONTHS = { Jan: 0, Feb: 1, Mar: 2, Apr: 3, May: 4, Jun: 5, Jul: 6, Aug: 7, Sep: 8, Oct: 9, Nov: 10, Dec: 11 };
const LINE = /^\S+ \S+ [^\[]+\[(0[1-9]|[12]\d|3[01])\/([A-Z][a-z]{2})\/(\d{4}):([01]\d|2[0-3]):([0-5]\d):([0-6]\d) ([+-])(\d{2})(\d{2})\] "((?:[^"\\]|\\.)*)" (\d{3}) (?:\d+|-)(?: "(?:[^"\\]|\\.)*" "((?:[^"\\]|\\.)*)".*|\s*)$/;
const NAME = new RegExp(BOTS.map((b) => b[0]).join("|"), "i"), BY = new Map(BOTS.map((b) => [b[0].toLowerCase(), b]));
const f = document.getElementById("al"), msg = document.getElementById("al-msg"), sum = document.getElementById("al-sum"), out = document.getElementById("al-out"), bad = document.getElementById("al-bad"), dl = document.getElementById("al-csv"), dlp = document.getElementById("al-pages"), example = f.log.value;
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const safe = (s) => (/^\s*[=+\-@]/.test(s) ? "'" + s : s);
const cell = (v) => { const s = safe(String(v)); return /[",\t\r\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s; };
const num = (n) => n.toLocaleString("en-US");
const lines = (n) => `${num(n)} line${n === 1 ? "" : "s"}`;
const utc = (t) => new Date(t).toISOString().slice(0, 19).replace("T", " ");
const codes = (r) => [...r.codes].sort((a, b) => b[1] - a[1] || a[0] - b[0]).map(([c, n]) => `${c} (${n})`).join(", ");
const byHits = (m) => [...m].sort((a, b) => b[1].hits - a[1].hits || (a[0] < b[0] ? -1 : 1));
const add = (m, key, code, t) => {
  let r = m.get(key);
  if (!r) m.set(key, (r = { hits: 0, codes: new Map(), first: t, last: t, pages: new Map() }));
  r.hits++; r.codes.set(code, (r.codes.get(code) || 0) + 1);
  if (t < r.first) r.first = t;
  if (t > r.last) r.last = t;
  return r;
};
const page = (req) => {
  const m = req.match(/^[A-Za-z]+ (.+?)(?: HTTP\/[\d.]+)?$/);
  return m ? m[1].replace(/^https?:\/\/[^/?#]*/i, "").replace(/[?#].*$/, "") || "/" : "(no page in the request)";
};
const parse = (line) => {
  const m = LINE.exec(line);
  if (!m || !(m[2] in MONTHS)) return null;
  const off = (+m[8] * 60 + +m[9]) * 60000 * (m[7] === "-" ? -1 : 1);
  return { t: Date.UTC(+m[3], MONTHS[m[2]], +m[1], +m[4], +m[5], +m[6]) - off, req: m[10], code: m[11], ua: m[12] };
};
let job = 0, timer = 0, sheets = [];
const row = (cells) => `<tr>${cells.map((c, i) => (i ? `<td>${c}</td>` : `<th scope="row">${c}</th>`)).join("")}</tr>`;
const grid = (label, heads, rows) => `<div class="al-scroll" role="region" aria-label="${label}" tabindex="0"><table class="cmp"><thead><tr>${heads.map((h) => `<th scope="col">${h}</th>`).join("")}</tr></thead><tbody>${rows.map(row).join("")}</tbody></table></div>`;
const fail = (text) => { msg.textContent = text; sum.innerHTML = out.innerHTML = bad.innerHTML = ""; out.hidden = dl.disabled = dlp.disabled = true; };
const show = (r, from) => {
  const parsed = r.read - r.bad, hits = [...r.bots.values()].reduce((s, b) => s + b.hits, 0), bots = byHits(r.bots);
  if (!r.read) return fail("Paste at least one access log line, or choose a file.");
  msg.textContent = from + (!parsed ? "No line is in the common or combined log format. Check that you copied whole lines, starting with the address and ending with the status and size or the user agent." :
    hits ? `${num(hits)} AI crawler hit${hits === 1 ? "" : "s"} in ${lines(r.read)}.` :
    r.noUa === parsed ? "These lines have no user agent, so no crawler can be named. Use a log in the combined format." : `No AI crawler named in ${lines(r.read)}.`) +
    (r.bad && parsed ? ` ${lines(r.bad)} did not parse.` : "") + (r.over ? ` Only the first ${num(MAX)} lines are read; ${num(r.over)} more left out.` : "");
  dl.disabled = dlp.disabled = !hits;
  out.hidden = !hits;
  sum.innerHTML = [["Lines read", r.read], ["AI crawler hits", hits], ["Other traffic", parsed - hits - r.noUa], ["No user agent", r.noUa], ["Not parsed", r.bad]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${num(x)}</b></div>`).join("");
  out.innerHTML = hits ? "<h2>Hits per AI crawler</h2>" + grid("Hits per AI crawler", ["Crawler", "Operator", "Fetches for", "Hits", "Pages", "Status codes", "First seen (UTC)", "Last seen (UTC)"], bots.map(([n, b]) => [n, BY.get(n.toLowerCase())[1], BY.get(n.toLowerCase())[2], num(b.hits), num(b.pages.size), codes(b), utc(b.first), utc(b.last)])) +
    "<h2>Top pages per crawler</h2>" + bots.map(([n, b], i) => `<details${i ? "" : " open"}><summary>${n} <span class="dim">${b.pages.size > TOP ? `top ${TOP} of ${num(b.pages.size)} pages` : `${num(b.pages.size)} page${b.pages.size === 1 ? "" : "s"}`}</span></summary>${grid(`Top pages for ${n}`, ["Page", "Hits", "Status codes", "First seen (UTC)", "Last seen (UTC)"], byHits(b.pages).slice(0, TOP).map(([p, x]) => [esc(p), num(x.hits), codes(x), utc(x.first), utc(x.last)]))}</details>`).join("") : "";
  bad.innerHTML = r.bad ? `<h3>Lines that did not parse</h3><ul class="post-list">${r.list.map((b) => `<li><b>Line ${num(b.n)}</b>: ${esc(b.text)}</li>`).join("")}</ul>${r.bad > r.list.length ? `<p class="p">The first ${SHOWN} are shown, ${num(r.bad - r.list.length)} more are not.</p>` : ""}` : "";
  sheets = [
    [["crawler", "operator", "fetches_for", "hits", "pages", "status_codes", "first_seen_utc", "last_seen_utc"], ...bots.map(([n, b]) => [...BY.get(n.toLowerCase()), b.hits, b.pages.size, codes(b), utc(b.first), utc(b.last)])],
    [["crawler", "page", "hits", "status_codes", "first_seen_utc", "last_seen_utc"], ...bots.flatMap(([n, b]) => byHits(b.pages).map(([p, x]) => [n, p, x.hits, codes(x), utc(x.first), utc(x.last)]))],
  ];
};
const analyze = async (text, from) => {
  const id = ++job, r = { read: 0, bad: 0, noUa: 0, over: 0, list: [], bots: new Map() };
  if (/^\x1f|\0/.test(text.slice(0, 4000))) return fail("That is not plain text. If the log is compressed, unzip it first.");
  for (let i = text.charCodeAt(0) === 0xfeff ? 1 : 0, n = 1; i < text.length; n++) {
    let end = text.indexOf("\n", i); if (end < 0) end = text.length;
    const line = text.slice(i, end).trim(); i = end + 1;
    if (n % BATCH === 0) {
      msg.textContent = `Reading, ${lines(n)} so far.`;
      await new Promise((go) => setTimeout(go));
      if (id !== job) return;
    }
    if (!line) continue;
    if (r.read === MAX) { r.over++; continue; }
    r.read++;
    const p = parse(line);
    if (!p) { r.bad++; if (r.list.length < SHOWN) r.list.push({ n, text: line.length > 300 ? line.slice(0, 300) + "..." : line }); continue; }
    if (p.ua === undefined) { r.noUa++; continue; }
    const m = NAME.exec(p.ua);
    if (m) add(add(r.bots, BY.get(m[0].toLowerCase())[0], p.code, p.t).pages, page(p.req), p.code, p.t);
  }
  show(r, from);
};
const hold = (text, what) => { clearTimeout(timer); f.log.value = ""; f.log.placeholder = `The ${what} is kept in memory and not drawn here. Type or paste here to replace it.`; analyze(text, what === "pasted log" ? "" : `${what}: `); };
f.log.addEventListener("input", () => { job++; f.file.value = ""; f.log.placeholder = ""; clearTimeout(timer); timer = setTimeout(() => analyze(f.log.value, ""), 200); });
f.log.addEventListener("paste", (e) => {
  const t = e.clipboardData ? e.clipboardData.getData("text/plain") : "";
  if (t.length > BIG) { e.preventDefault(); f.file.value = ""; hold(t, "pasted log"); }
  else if (f.log.value === example) f.log.select();
});
f.file.addEventListener("change", async () => {
  const file = f.file.files[0]; if (!file) return;
  clearTimeout(timer);
  const id = ++job;
  if (file.size > BYTES) return fail("That file is over 50 MB. Split it, or keep only the AI crawler lines with the grep command below.");
  msg.textContent = `Reading ${file.name}.`;
  try { const t = await file.text(); if (id === job) hold(t, file.name); } catch { if (id === job) fail("The file could not be read. Choose it again, or paste its lines."); }
});
f.addEventListener("submit", (e) => e.preventDefault());
const save = (i, name) => {
  const a = document.createElement("a"), href = URL.createObjectURL(new Blob(["﻿" + sheets[i].map((r) => r.map(cell).join(",")).join("\r\n")], { type: "text/csv;charset=utf-8" }));
  a.href = href; a.download = name; a.click();
  setTimeout(() => URL.revokeObjectURL(href), 1000);
};
dl.addEventListener("click", () => save(0, "ai-crawlers.csv"));
dlp.addEventListener("click", () => save(1, "ai-crawler-pages.csv"));
analyze(f.log.value, "");
