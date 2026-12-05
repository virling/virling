const f = document.getElementById("cpl"), body = document.getElementById("cpl-rows"), tot = document.getElementById("cpl-total"), sum = document.getElementById("cpl-sum");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, s, l) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td><td><input name="s" type="number" min="0" step="0.01" aria-label="Spend" value="${s}"></td><td><input name="l" type="number" min="0" step="1" aria-label="Leads" value="${l}"></td><td data-o></td><td data-o></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows], rate = f.rate.value === "" ? 0 : Math.min(100, Math.max(0, +f.rate.value || 0)) / 100, deal = f.deal.value === "" ? 0 : Math.max(0, +f.deal.value || 0);
  trs.forEach((tr) => (tr.querySelector("[data-rm]").disabled = trs.length < 2));
  const rows = trs.map((tr, i) => {
    const q = (n) => tr.querySelector(`[name=${n}]`);
    return { tr, name: q("name").value.trim() || "Channel " + (i + 1), s: Math.max(0, +q("s").value || 0), l: Math.max(0, +q("l").value || 0) };
  });
  const t = rows.reduce((a, x) => ({ s: a.s + x.s, l: a.l + x.l }), { s: 0, l: 0 });
  const cpc = (s, l) => (l > 0 ? (rate > 0 ? usd(s / l / rate) : "Add a rate") : "No leads");
  let best = null;
  rows.forEach((x) => { if (x.l > 0 && (!best || x.s / x.l < best.s / best.l)) best = x; });
  rows.forEach((x) => {
    const [a, b] = x.tr.querySelectorAll("[data-o]");
    a.innerHTML = x.l > 0 ? usd(x.s / x.l) + (x === best ? ' <span class="dim">lowest</span>' : "") : "No leads";
    b.textContent = cpc(x.s, x.l);
    x.tr.style.background = x === best ? "var(--revenue-soft)" : "";
  });
  const blended = t.l > 0 ? usd(t.s / t.l) : "No data";
  tot.innerHTML = `<tr><th scope="row">Total</th><td><b>${usd(t.s)}</b></td><td><b>${t.l.toLocaleString("en-US")}</b></td><td><b>${blended}</b></td><td><b>${cpc(t.s, t.l)}</b></td><td></td></tr>`;
  const stats = [["Blended cost per lead", blended], ["Lowest cost per lead channel", best ? esc(best.name) : "No data"]];
  if (rate > 0) stats.push(["Blended cost per customer", cpc(t.s, t.l)], ["New customers", (t.l * rate).toLocaleString("en-US", { maximumFractionDigits: 1 })]);
  if (rate > 0 && deal > 0) stats.push(["Revenue per lead", usd(rate * deal)]);
  sum.innerHTML = stats.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); } });
document.getElementById("cpl-add").addEventListener("click", () => { add("", 0, 0); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Paid search", 3000, 50);
add("Paid social", 2000, 100);
add("Content", 1200, 50);
calc();
