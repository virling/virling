const f = document.getElementById("mk"), out = document.getElementById("mk-out"), read = document.getElementById("mk-read");
const one = ["price", "markup", "margin"], MAX = 1e7;
const usd = (n) => { const r = Math.round(n * 100) / 100; return (r < 0 ? "-$" : "$") + Math.abs(r).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 }); };
const pct = (n) => n.toLocaleString("en-US", n && Math.abs(n) < 0.01 ? { maximumSignificantDigits: 2 } : { maximumFractionDigits: n > 99.99 && n < 100 ? 8 : 2 }) + "%";
const blank = (i) => i.value === "" && !i.validity.badInput;
const priceOf = (v) => +(v.price ?? (v.markup !== null ? v.cost * (1 + v.markup / 100) : v.cost / (1 - v.margin / 100))).toPrecision(12);
const problem = (v) => {
  const all = Object.values(v), filled = one.filter((k) => v[k] !== null).length;
  if (all.some(Number.isNaN)) return "Enter numbers only.";
  if (all.some((n) => n < 0)) return "Enter numbers of zero or more.";
  if (v.cost === null) return "Enter a cost.";
  if (v.cost < 0.01) return "Enter a cost of at least $0.01. Markup is a share of the cost, so it needs one.";
  if (filled < 1) return "Enter a price, a markup or a margin.";
  if (filled > 1) return "Fill in only one of price, markup and margin.";
  if (v.price !== null && v.price < 0.01) return "Enter a price of at least $0.01.";
  if (v.margin >= 100) return "Margin must be below 100%. It is the share of the price left after the cost, so it cannot reach 100% when the product costs something.";
  if (v.fee > 100) return "Enter a payment fee of at most 100%.";
  if (v.cost > MAX || v.price > MAX || v.fixed > MAX) return "Enter amounts of at most $10 million.";
  if (priceOf(v) > MAX) return "That gives a price above $10 million. Enter a lower cost, markup or margin.";
  return "";
};
const calc = () => {
  const get = (k) => { const i = f.elements[k]; return i.validity.badInput ? NaN : blank(i) ? null : +i.value; };
  const v = Object.fromEntries(["cost", ...one, "fee", "fixed"].map((k) => [k, get(k)]));
  const show = (...x) => { out.innerHTML = ["Price", "Markup", "Margin", "Profit per sale", "Profit after payment fee"].map((n, i) => `<div><span class="dim">${n}</span><b>${x[i]}</b></div>`).join(""); };
  const msg = problem(v);
  if (msg) {
    show("No data", "No data", "No data", "No data", "No data");
    read.textContent = msg;
    return;
  }
  const p = priceOf(v), profit = p - v.cost, mk = v.markup ?? profit / v.cost * 100, mg = v.margin ?? profit / p * 100;
  const net = +(profit - p * v.fee / 100 - v.fixed).toFixed(8);
  show(usd(p), pct(mk), pct(mg), usd(profit), v.fee === null && v.fixed === null ? "Add a fee" : usd(net));
  read.textContent = `A cost of ${usd(v.cost)} and a price of ${usd(p)} is a markup of ${pct(mk)} and a margin of ${pct(mg)}.` + (profit < 0 ? " The price is below the cost, so each sale loses money." : net < 0 ? " The payment fee is more than the profit, so each sale loses money." : "");
};
document.getElementById("mk-rows").innerHTML = [10, 20, 25, 30, 40, 50, 75, 100, 150, 200, 300, 400].map((m) => `<tr><th scope="row">${pct(m)}</th><td>${pct(m / (100 + m) * 100)}</td><td>${+(1 + m / 100).toFixed(2)} &times; cost</td></tr>`).join("");
f.addEventListener("input", (e) => {
  if (one.includes(e.target.name) && !blank(e.target)) one.forEach((k) => { if (k !== e.target.name) f.elements[k].value = ""; });
  calc();
});
f.addEventListener("submit", (e) => e.preventDefault());
calc();
