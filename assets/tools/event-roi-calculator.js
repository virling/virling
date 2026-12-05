const f = document.getElementById("evroi"), out = document.getElementById("evroi-out"), msg = document.getElementById("evroi-msg");
const num = (n, d) => n.toLocaleString("en-US", { maximumFractionDigits: d });
const fmt = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: n % 1 ? 2 : 0, maximumFractionDigits: 2 });
const pct = (n) => num((Math.round(n * 1000) / 10) || 0, 1) + "%";
const problem = (i) => {
  if (i.validity.badInput || i.value === "") return "must be a number. Enter 0 if there is none.";
  if (+i.value < 0) return "cannot be below 0.";
  if (+i.value > +i.max) return i.max === "100" ? "cannot be above 100%." : "cannot be above " + num(+i.max) + ".";
  if (i.step === "1" && +i.value % 1) return "must be a whole number.";
  return "";
};
const calc = () => {
  let text = "";
  f.querySelectorAll("input").forEach((i) => {
    const p = problem(i);
    if (p) i.setAttribute("aria-invalid", "true"); else i.removeAttribute("aria-invalid");
    if (p && !text) text = i.dataset.n + " " + p;
  });
  if (msg.textContent !== text) msg.textContent = text;
  if (text) { out.innerHTML = ""; return; }
  const v = (n) => +f[n].value, cents = (n) => Math.round(n * 100) / 100;
  const cost = cents(v("booth") + v("travel") + v("days") * v("day")), leads = v("leads"), each = cents(v("value"));
  const won = leads * v("rate") / 100, worth = cents(won * each), need = each > 0 ? Math.ceil(Math.round(cost * 100) / Math.round(each * 100)) : 0;
  const rows = [
    ["Total cost", fmt(cost), `${fmt(v("booth"))} + ${fmt(v("travel"))} + ${num(v("days"), 2)} &times; ${fmt(v("day"))}`],
    ["Cost per lead", leads > 0 ? fmt(cents(cost / leads)) : "Add leads", leads > 0 ? `${fmt(cost)} / ${num(leads)}` : ""],
    ["Customers to break even", each > 0 ? num(need) : "Add a value", each > 0 ? `${fmt(cost)} / ${fmt(each)}, rounded up` : ""],
    ["Customers expected", num(won, 2), `${num(leads)} &times; ${num(v("rate"), 2)}%`],
    ["ROI", cost > 0 ? pct((worth - cost) / cost) : "Add a cost", cost > 0 ? `(${num(won, 2)} &times; ${fmt(each)} - ${fmt(cost)}) / ${fmt(cost)}` : ""],
  ];
  out.innerHTML = rows.map(([k, val, how]) => `<div><span class="dim">${k}</span><b>${val}</b>${how && `<span class="dim">${how}</span>`}</div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
