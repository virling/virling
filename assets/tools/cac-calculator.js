const f = document.getElementById("cac"), body = document.getElementById("cac-rows"), tot = document.getElementById("cac-total"), sum = document.getElementById("cac-sum");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, s, c) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Channel" value="${esc(name)}"></td><td><input name="s" type="number" min="0" step="0.01" aria-label="Spend" value="${s}"></td><td><input name="c" type="number" min="0" step="1" aria-label="New paying customers" value="${c}"></td><td data-o></td><td data-o></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows], shared = Math.max(0, +f.shared.value || 0);
  trs.forEach((tr) => (tr.querySelector("[data-rm]").disabled = trs.length < 2));
  const rows = trs.map((tr, i) => {
    const q = (n) => tr.querySelector(`[name=${n}]`);
    return { tr, name: q("name").value.trim() || "Channel " + (i + 1), s: Math.max(0, +q("s").value || 0), c: Math.max(0, +q("c").value || 0) };
  });
  const t = rows.reduce((a, x) => ({ s: a.s + x.s, c: a.c + x.c }), { s: 0, c: 0 });
  const per = t.c > 0 ? shared / t.c : 0;
  let best = null;
  rows.forEach((x) => { if (x.c > 0 && (!best || x.s / x.c < best.s / best.c)) best = x; });
  rows.forEach((x) => {
    const [a, b] = x.tr.querySelectorAll("[data-o]");
    a.textContent = x.c > 0 ? usd(x.s / x.c) : "No customers";
    b.innerHTML = x.c > 0 ? usd(x.s / x.c + per) + (x === best ? ' <span class="dim">lowest</span>' : "") : "No customers";
    x.tr.style.background = x === best ? "var(--revenue-soft)" : "";
  });
  const paid = t.c > 0 ? usd(t.s / t.c) : "No data", full = t.c > 0 ? usd((t.s + shared) / t.c) : "No data";
  tot.innerHTML = `<tr><th scope="row">Total</th><td><b>${usd(t.s)}</b></td><td><b>${t.c.toLocaleString("en-US")}</b></td><td><b>${paid}</b></td><td><b>${full}</b></td><td></td></tr>`;
  sum.innerHTML = [["Blended CAC", full], ["Blended CAC, spend only", paid], ["Lowest CAC channel", best ? esc(best.name) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
body.addEventListener("click", (e) => { const b = e.target.closest("[data-rm]"); if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); } });
document.getElementById("cac-add").addEventListener("click", () => { add("", 0, 0); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Paid search", 3000, 20);
add("Paid social", 2000, 8);
add("Content", 1200, 12);
calc();
