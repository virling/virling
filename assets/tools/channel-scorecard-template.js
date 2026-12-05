const f = document.getElementById("sc-form"), tb = document.querySelector("#sc-tb tbody"), msg = document.getElementById("sc-status"), dl = document.getElementById("sc-csv");
const num = (s) => { const n = parseFloat(String(s).replace(/[^0-9.-]/g, "")); return isFinite(n) ? n : 0; };
const fmt = (n, d = 0) => n.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: 2 });
const field = (q) => { q = String(q); return /[",\n]/.test(q) ? '"' + q.replace(/"/g, '""') + '"' : q; };
let csv = "";
const render = () => {
  const c = f.cur.value.trim(), money = (n, d) => (c.length > 1 ? fmt(n, d) + " " + c : c + fmt(n, d));
  const rows = [...tb.querySelectorAll("tr")].map((tr) => { const g = (k) => tr.querySelector(`[data-k=${k}]`).value.trim(); return { tr, name: g("name"), v: num(g("vis")), s: num(g("sign")), c: num(g("cust")), r: num(g("rev")), p: num(g("spend")) }; });
  const on = rows.filter((r) => r.name), t = on.reduce((a, r) => ({ v: a.v + r.v, s: a.s + r.s, c: a.c + r.c, r: a.r + r.r, p: a.p + r.p, pc: a.pc + (r.p > 0 ? r.c : 0) }), { v: 0, s: 0, c: 0, r: 0, p: 0, pc: 0 });
  const rpvAll = t.v ? t.r / t.v : 0, cacAll = t.pc ? t.p / t.pc : null;
  const score = (r) => {
    const rpv = r.v ? r.r / r.v : 0, cac = r.p > 0 ? (r.c ? r.p / r.c : Infinity) : null;
    const vd = r.p > 0 && (r.c === 0 || (cacAll !== null && cac > 2 * cacAll)) ? "Cut" : r.c > 0 && rpv >= rpvAll && (cac === null || cacAll === null || cac <= cacAll) ? "Keep" : "Test";
    return { rpv, cac, vd, cacTxt: cac === null ? "-" : cac === Infinity ? "no customers" : money(cac) };
  };
  rows.forEach((r) => { const s = score(r); r.sc = s; r.tr.querySelector("[data-rpv]").textContent = r.v ? money(s.rpv, 2) : "-"; r.tr.querySelector("[data-cac]").textContent = s.cacTxt; r.tr.querySelector("[data-vd]").textContent = r.name ? s.vd : ""; });
  const set = (id, v) => (document.getElementById(id).textContent = v);
  set("t-vis", fmt(t.v)); set("t-sign", fmt(t.s)); set("t-cust", fmt(t.c)); set("t-rev", fmt(t.r)); set("t-rpv", t.v ? money(rpvAll, 2) : "-"); set("t-spend", fmt(t.p)); set("t-cac", cacAll === null ? "-" : money(cacAll));
  const m = f.month.value.trim(), r2 = (n) => Math.round(n * 100) / 100;
  const out = [["month", "channel", "visitors", "signups_or_trials", "paying_customers", "revenue", "revenue_per_visitor", "spend", "cac", "verdict"], ...on.map((r) => [m, r.name, r.v, r.s, r.c, r.r, r.v ? r2(r.sc.rpv) : "", r.p || "", r.sc.cac === null || r.sc.cac === Infinity ? "" : r2(r.sc.cac), r.sc.vd.toLowerCase()]), [m, "Total", t.v, t.s, t.c, t.r, t.v ? r2(rpvAll) : "", t.p || "", cacAll === null ? "" : r2(cacAll), ""]];
  csv = out.map((r) => r.map(field).join(",")).join("\n") + "\n";
  dl.href = "data:text/csv;charset=utf-8," + encodeURIComponent(csv);
};
const copy = document.getElementById("sc-copy");
copy.addEventListener("click", async () => { try { await navigator.clipboard.writeText(csv); copy.textContent = "Copied"; } catch { msg.textContent = "Copy is blocked here; use Download CSV."; } setTimeout(() => (copy.textContent = "Copy as CSV"), 1500); });
document.getElementById("sc-add").addEventListener("click", () => { const tr = tb.lastElementChild.cloneNode(true); tr.querySelectorAll("input").forEach((i) => (i.value = "")); tb.append(tr); render(); tr.querySelector("input").focus(); });
document.querySelector(".sc").addEventListener("input", render);
render();
