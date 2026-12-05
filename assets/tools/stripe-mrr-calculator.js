const EXAMPLE = `id,Status,Plan Amount,Plan Interval,Plan Interval Count,Quantity,Currency
sub_example01,active,20.00,month,1,1,usd
sub_example02,active,20.00,month,1,1,usd
sub_example03,active,20.00,month,1,1,usd
sub_example04,active,50.00,month,1,3,usd
sub_example05,active,50.00,month,1,3,usd
sub_example06,active,480.00,year,1,1,usd
sub_example07,past_due,50.00,month,1,1,usd
sub_example08,active,90.00,month,3,1,usd
sub_example09,active,10.00,week,1,1,usd
sub_example10,trialing,20.00,month,1,1,usd
sub_example11,canceled,50.00,month,1,1,usd
sub_example12,canceled,20.00,month,1,1,usd
sub_example13,incomplete,20.00,month,1,1,usd`;
const FIELDS = [
  ["status", "subscription status", "status", (h) => h.includes("status")],
  ["amount", "price amount", "amount", (h) => h.includes("amount") && !/discount|tax|fee|balance|credit|refund|paid|due|remaining|total/.test(h)],
  ["interval", "billing interval (month, year, week or day)", "interval", (h) => h.includes("interval") && !h.includes("count")],
  ["count", "interval count", "interval count", (h) => h.includes("interval") && h.includes("count")],
  ["qty", "quantity", "quantity", (h) => h.includes("quantity") || h === "qty"],
  ["cur", "currency", "currency", (h) => h.includes("currency")],
];
const COUNTED = new Set(["active", "past due"]);
const ZERO = new Set(["bif", "clp", "djf", "gnf", "jpy", "kmf", "krw", "mga", "pyg", "rwf", "ugx", "vnd", "vuv", "xaf", "xof", "xpf"]);
const BYTES = 50 * 1024 * 1024;
const f = document.getElementById("sm"), msg = document.getElementById("sm-msg"), sum = document.getElementById("sm-sum"), out = document.getElementById("sm-out"), units = [...f.querySelectorAll("[data-unit]")];
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const num = (n) => n.toLocaleString("en-US");
const norm = (s) => s.toLowerCase().replace(/[^a-z0-9]+/g, " ").trim();
const money = (n, cur) => {
  try { if (cur) return n.toLocaleString("en-US", { style: "currency", currency: cur.toUpperCase() }); } catch {}
  return n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 }) + (cur ? " " + cur.toUpperCase() : "");
};
const csv = (t) => {
  const first = t.slice(0, t.indexOf("\n") >>> 0), d = (first.match(/;/g) || []).length > (first.match(/,/g) || []).length ? ";" : ",";
  const rows = []; let row = [], cell = "", q = false;
  for (let i = 0; i < t.length; i++) {
    const c = t[i];
    if (q) { if (c !== '"') cell += c; else if (t[i + 1] === '"') { cell += '"'; i++; } else q = false; }
    else if (c === '"') q = true;
    else if (c === d) { row.push(cell); cell = ""; }
    else if (c === "\n" || c === "\r") { if (c === "\r" && t[i + 1] === "\n") i++; row.push(cell); rows.push(row); row = []; cell = ""; }
    else cell += c;
  }
  if (cell || row.length) { row.push(cell); rows.push(row); }
  return rows.filter((r) => r.some((c) => c.trim()));
};
const pick = (heads) => {
  const used = new Set(), cols = {};
  for (const [key, , exact, test] of FIELDS) {
    const hits = heads.map((h, i) => [norm(h), i]).filter(([h, i]) => !used.has(i) && test(h));
    hits.sort((a, b) => (b[0] === exact) - (a[0] === exact) || a[0].length - b[0].length);
    if (hits.length) { cols[key] = hits[0][1]; used.add(hits[0][1]); }
  }
  return cols;
};
const perMonth = (s) => {
  const v = s.toLowerCase();
  if (/year|annual/.test(v)) return 1 / 12;
  if (/quarter/.test(v)) return 1 / 3;
  if (/month/.test(v)) return 1;
  if (/week/.test(v)) return 52 / 12;
  if (/day|daily/.test(v)) return 365 / 12;
  return 0;
};
let data = null, from = "";
const setUnit = (u) => units.forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.unit === u)));
const fail = (text) => { data = null; msg.textContent = text; sum.innerHTML = out.innerHTML = ""; };
const load = (text, label) => {
  if (/^PK|\0/.test(text.slice(0, 4000))) return fail("That is not a CSV file. If it is a spreadsheet or zip, export or unzip it as CSV first.");
  const rows = csv(text.charCodeAt(0) === 0xfeff ? text.slice(1) : text);
  if (rows.length < 2) return fail(label + "The file needs a header row and at least one subscription.");
  const heads = rows[0], cols = pick(heads), need = FIELDS.filter(([k], i) => i < 3 && cols[k] === undefined);
  if (need.length) return fail(`${label}No column was found for the ${need.map((x) => x[1]).join(", the ")}. In Stripe, export the subscriptions again and choose all columns, then drop the new file.`);
  const list = rows.slice(1).map((r, i) => ({ n: i + 2, cell: (k) => (cols[k] === undefined ? "" : (r[cols[k]] || "").trim()) }));
  const dotted = list.some((r) => /\.\d/.test(r.cell("amount")));
  data = { cols, heads, list }; from = label; setUnit(dotted ? "whole" : "cents");
  show(dotted ? "whole" : "cents");
};
const show = (u) => {
  const { cols, heads, list } = data, by = new Map(), statuses = new Map(), bad = [];
  for (const r of list) {
    const st = norm(r.cell("status")) || "(blank)";
    statuses.set(st, (statuses.get(st) || 0) + 1);
    if (!COUNTED.has(st)) continue;
    const raw = r.cell("amount"), amt = Number(raw.replace(/[^\d.\-]/g, "")), iv = r.cell("interval");
    const cnt = cols.count === undefined || !r.cell("count") ? +(iv.match(/\d+/) || [1])[0] : Number(r.cell("count"));
    const qty = cols.qty === undefined || !r.cell("qty") ? 1 : Number(r.cell("qty").replace(/,/g, ""));
    const pm = perMonth(iv), cur = r.cell("cur").toLowerCase();
    if (!/\d/.test(raw) || !isFinite(amt) || !pm || !(cnt > 0) || !(qty >= 0)) { bad.push(r.n); continue; }
    const m = ((u === "cents" && !ZERO.has(cur) ? amt / 100 : amt) * qty * pm) / cnt;
    const c = by.get(cur) || { mrr: 0, subs: 0 };
    c.mrr += m; c.subs++; by.set(cur, c);
  }
  const curs = [...by].sort((a, b) => b[1].subs - a[1].subs), subs = curs.reduce((s, [, c]) => s + c.subs, 0);
  const missing = FIELDS.slice(3).filter(([k]) => cols[k] === undefined).map(([k, name]) => (k === "count" ? `No ${name} column, so each row is read as billed every 1 interval.` : k === "qty" ? `No ${name} column, so each row is read as 1 unit.` : `No ${name} column, so all rows are read as one currency.`));
  msg.textContent = from + (subs ? `${num(subs)} of ${num(list.length)} subscription${list.length === 1 ? "" : "s"} counted.` : `None of the ${num(list.length)} rows is active or past due, so MRR is 0.`) +
    (bad.length ? ` ${num(bad.length)} counted row${bad.length === 1 ? "" : "s"} had an amount, interval or quantity that could not be read (row ${bad.slice(0, 10).join(", ")}${bad.length > 10 ? " and more" : ""}).` : "") + (missing.length ? " " + missing.join(" ") : "") + (missing.length || bad.length ? " Exporting with all columns may fix this." : "");
  const top = curs[0];
  sum.innerHTML = top ? [[`MRR${curs.length > 1 ? ` (${top[0].toUpperCase()})` : ""}`, money(top[1].mrr, top[0])], ["ARR", money(top[1].mrr * 12, top[0])], ["Active subscriptions", num(curs.length > 1 ? top[1].subs : subs)], ["ARPU per subscription", money(top[1].mrr / top[1].subs, top[0])]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${esc(x)}</b></div>`).join("") : "";
  const used = FIELDS.filter(([k]) => cols[k] !== undefined).map(([k, name]) => `${name}: <code>${esc(heads[cols[k]])}</code>`).join(", ");
  out.innerHTML = (curs.length > 1 ? `<h3>MRR by currency</h3><div style="overflow-x:auto"><table class="cmp"><thead><tr><th scope="col">Currency</th><th scope="col">MRR</th><th scope="col">ARR</th><th scope="col">Subscriptions</th><th scope="col">ARPU</th></tr></thead><tbody>${curs.map(([c, x]) => `<tr><th scope="row">${esc(c.toUpperCase() || "(blank)")}</th><td>${esc(money(x.mrr, c))}</td><td>${esc(money(x.mrr * 12, c))}</td><td>${num(x.subs)}</td><td>${esc(money(x.mrr / x.subs, c))}</td></tr>`).join("")}</tbody></table></div><p class="fine-note">Currencies are not converted, so they are not added together.</p>` : "") +
    `<h3>Rows by status</h3><div style="overflow-x:auto"><table class="cmp"><thead><tr><th scope="col">Status</th><th scope="col">Rows</th><th scope="col">In MRR</th></tr></thead><tbody>${[...statuses].sort((a, b) => b[1] - a[1]).map(([s, n]) => `<tr><th scope="row">${esc(s)}</th><td>${num(n)}</td><td>${COUNTED.has(s) ? "Yes" : "No"}</td></tr>`).join("")}</tbody></table></div><p class="fine-note">Columns used: ${used}.</p>`;
};
const read = async (file) => {
  if (!file) return;
  if (file.size > BYTES) return fail("That file is over 50 MB. Filter the export in Stripe to fewer subscriptions and export again.");
  msg.textContent = `Reading ${file.name}.`;
  try { load(await file.text(), `${file.name}: `); } catch { fail("The file could not be read. Choose it again."); }
};
f.file.addEventListener("change", () => read(f.file.files[0]));
f.addEventListener("dragover", (e) => e.preventDefault());
f.addEventListener("drop", (e) => { e.preventDefault(); read(e.dataTransfer.files[0]); });
f.addEventListener("submit", (e) => e.preventDefault());
units.forEach((b) => b.addEventListener("click", () => { setUnit(b.dataset.unit); if (data) show(b.dataset.unit); }));
document.getElementById("sm-example").addEventListener("click", () => { f.file.value = ""; load(EXAMPLE, "Made-up example: "); });
load(EXAMPLE, "Made-up example: ");
