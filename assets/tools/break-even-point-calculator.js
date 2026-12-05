const f = document.getElementById("be"), out = document.getElementById("be-out"), read = document.getElementById("be-read");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: n && Math.abs(n) < 0.01 ? 6 : 2 });
const num = (n) => n.toLocaleString("en-US");
const MAX = 1e9;
const problem = (v) => {
  if (Object.values(v).some((n) => n === null)) return "Enter numbers only. Fixed costs, price and variable cost are required; the fee and target profit fields can stay empty.";
  if (Object.values(v).some((n) => n < 0)) return "Enter amounts of zero or more.";
  if (v.fixed === 0) return "Enter fixed costs above zero. With none there is nothing to cover.";
  if (v.price === 0) return "Enter a price above zero.";
  if (v.feepct > 100) return "Enter a payment fee of at most 100%.";
  if (Math.max(...Object.values(v)) > MAX) return "Enter amounts of at most $1 billion.";
  return "";
};
const calc = () => {
  const get = (k, optional) => { const i = f.elements[k]; return i.value === "" ? (optional && !i.validity.badInput ? 0 : null) : Number.isFinite(+i.value) ? +i.value : null; };
  const v = { fixed: get("fixed"), price: get("price"), variable: get("variable"), feepct: get("feepct", true), feefix: get("feefix", true), target: get("target", true) };
  const show = (be, rev, margin, goal) => { out.innerHTML = [["Units to break even", be], ["Revenue to break even", rev], ["Margin per sale", margin], ["Units for target profit", goal]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join(""); };
  const msg = problem(v);
  if (msg) {
    show("No data", "No data", "No data", "No data");
    read.textContent = msg;
    return;
  }
  const margin = +(v.price - v.variable - v.price * v.feepct / 100 - v.feefix).toFixed(6) || 0;
  if (margin <= 0) {
    show("Never", "Never", usd(margin), "Never");
    read.textContent = `This never breaks even: ${v.price <= v.variable ? "the price is at or below the variable cost" : "variable cost and payment fees take the whole price"}, so more sales do not cover the fixed costs.`;
    return;
  }
  const units = (n) => Math.ceil(+(n / margin).toPrecision(12));
  const be = units(v.fixed), goal = units(v.fixed + v.target);
  const sales = (n) => `${num(n)} ${n === 1 ? "sale" : "sales"}`;
  show(num(be), usd(be * v.price), usd(margin), v.target ? num(goal) : "No target");
  read.textContent = `You break even at ${sales(be)} a month, ${usd(be * v.price)} of revenue.` + (v.target ? ` For ${usd(v.target)} of profit you need ${sales(goal)}, ${usd(goal * v.price)} of revenue.` : "");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
