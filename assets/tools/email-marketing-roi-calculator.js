const f = document.getElementById("eroi"), out = document.getElementById("eroi-out"), msg = document.getElementById("eroi-msg");
const fmt = (n, max) => (Math.abs(n) < 0.5 * 10 ** -max ? "$0.00" : (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: max }));
const pct = (n) => ((Math.round(n * 1000) / 10) || 0).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const problem = (i) => {
  if (i.validity.badInput || i.value === "") return "must be a number. Enter 0 if there is none.";
  if (+i.value < 0) return "cannot be below 0.";
  if (+i.value > +i.max) return i.max === "100" ? "cannot be above 100%." : "cannot be above " + (+i.max).toLocaleString("en-US") + ".";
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
  const sent = +f.sent.value, rev = sent * (+f.ctr.value / 100) * (+f.cvr.value / 100) * +f.aov.value;
  const cost = +f.soft.value + +f.hours.value * +f.rate.value, profit = rev * (+f.margin.value / 100) - cost;
  const rows = [
    ["Revenue", fmt(rev, 2)],
    ["Revenue per email sent", sent > 0 ? fmt(rev / sent, 4) : "Add emails sent"],
    [profit < 0 ? "Loss" : "Profit", fmt(Math.abs(profit), 2)],
    ["ROI", cost > 0 ? pct(profit / cost) : "Add a cost"],
  ];
  out.innerHTML = rows.map(([k, val]) => `<div><span class="dim">${k}</span><b>${val}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
