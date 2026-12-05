const f = document.getElementById("arr"), body = document.getElementById("arr-rows"), out = document.getElementById("arr-out"), how = document.getElementById("arr-how");
const m = document.getElementById("m"), menu = document.getElementById("m-menu"), items = [...menu.children];
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + "%";
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const add = (name, n, p) => {
  const tr = document.createElement("tr");
  tr.innerHTML = `<td><input name="name" type="text" aria-label="Plan" value="${esc(name)}"></td><td><input name="n" type="number" min="0" step="1" aria-label="Subscribers" value="${n}"></td><td><input name="p" type="number" min="0" step="0.01" aria-label="Monthly price" value="${p}"></td><td data-mrr></td><td><button class="btn sm light" type="button" data-rm>Remove</button></td>`;
  body.appendChild(tr);
};
const calc = () => {
  const plans = m.dataset.value === "plans", trs = [...body.rows];
  let mrr = 0;
  trs.forEach((tr) => {
    tr.querySelector("[data-rm]").disabled = trs.length < 2;
    const x = +tr.querySelector("[name=n]").value * +tr.querySelector("[name=p]").value;
    tr.querySelector("[data-mrr]").textContent = usd(x);
    mrr += x;
  });
  if (!plans) mrr = +f.elements.mrr.value;
  const net = +f.elements.new.value - +f.elements.churn.value, g = mrr > 0 ? net / mrr : NaN, ok = g >= -1;
  out.innerHTML = [["MRR", usd(mrr)], ["ARR now", usd(mrr * 12)], ["Net new MRR", usd(net)], ["Net new ARR", usd(net * 12)], ["Net rate per month", ok ? pct(g) : "No data"], ["ARR in 12 months", ok ? usd(mrr * 12 * Math.pow(1 + g, 12)) : "No data"]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  how.textContent = ok
    ? `ARR is ${usd(mrr)} of MRR times 12. Net new ARR is ${usd(net)} of new minus churned MRR, times 12. ${usd(net)} is ${pct(g)} of MRR, and ARR in 12 months grows ARR by that rate once a month for 12 months.`
    : "Enter MRR above 0, and churned MRR no larger than MRR plus new MRR, to see the net rate and ARR in 12 months.";
};
const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = "m-" + el.dataset.value); };
const show = (open) => {
  menu.hidden = !open;
  m.setAttribute("aria-expanded", String(open));
  if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
};
const pick = (el) => {
  items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
  m.dataset.value = el.dataset.value;
  document.getElementById("m-value").textContent = el.textContent;
  const plans = el.dataset.value === "plans";
  document.getElementById("mrr-field").style.display = plans ? "none" : "";
  document.getElementById("plans").style.display = document.getElementById("plans-add").style.display = plans ? "" : "none";
  show(false);
  m.focus();
  calc();
};
m.addEventListener("click", () => show(menu.hidden));
m.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
menu.addEventListener("keydown", (e) => {
  const at = items.findIndex((i) => i.classList.contains("on"));
  if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
  else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
  else if (e.key === "Escape" || e.key === "Tab") { show(false); m.focus(); }
});
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest(".tool-pick")) show(false); });
body.addEventListener("click", (e) => {
  const b = e.target.closest("[data-rm]");
  if (b && body.rows.length > 1) { b.closest("tr").remove(); calc(); }
});
document.getElementById("arr-add").addEventListener("click", () => { add("", 0, 0); calc(); body.lastElementChild.querySelector("input").focus(); });
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
add("Starter", 100, 20);
add("Pro", 80, 50);
add("Business", 20, 200);
calc();
