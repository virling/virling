const f = document.getElementById("mrr"), body = document.getElementById("mrr-rows"), sum = document.getElementById("mrr-sum");
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, n, p, yearly) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Plan" value="${esc(name)}"></td><td><input name="n" type="number" min="0" step="1" aria-label="Subscribers" value="${n}"></td><td><input name="p" type="number" min="0" step="0.01" aria-label="Price" value="${p}"></td><td><button class="btn sm light" type="button" data-iv aria-label="Billing interval, click to switch" data-yearly="${yearly ? 1 : 0}">${yearly ? "Yearly" : "Monthly"}</button></td><td data-mrr></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const trs = [...body.rows];
  let mrr = 0;
  trs.forEach((tr) => {
    tr.querySelector("[data-rm]").disabled = trs.length < 2;
    const q = (n) => +tr.querySelector(`[name=${n}]`).value;
    const m = (q("n") * q("p")) / (tr.querySelector("[data-iv]").dataset.yearly === "1" ? 12 : 1);
    tr.querySelector("[data-mrr]").textContent = usd(m);
    mrr += m;
  });
  const v = (n) => +f.elements[n].value;
  const net = v("new") + v("exp") - v("con") - v("churn");
  sum.innerHTML = [["MRR", usd(mrr)], ["ARR", usd(mrr * 12)], ["Net new MRR", usd(net)], ["MRR at start of month", usd(mrr - net)]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
body.addEventListener("click", (e) => {
  const iv = e.target.closest("[data-iv]");
  if (iv) { const y = iv.dataset.yearly !== "1"; iv.dataset.yearly = y ? "1" : "0"; iv.textContent = y ? "Yearly" : "Monthly"; calc(); return; }
  const b = e.target.closest("[data-rm]");
  if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); }
});
document.getElementById("mrr-add").addEventListener("click", () => { add("", 0, 0, false); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Starter", 100, 20, false);
add("Pro", 40, 50, false);
add("Pro yearly", 25, 480, true);
calc();
