const f = document.getElementById("ctr"), out = document.getElementById("ctr-out"), read = document.getElementById("ctr-read");
const num = (n) => n.toLocaleString("en-US", n > 0 && n < 0.01 ? { maximumSignificantDigits: 2 } : { maximumFractionDigits: 2 });
const pct = (n) => num(n) + "%";
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: n && n < 0.01 ? 6 : 2 });
const MAX = 1e9;
const problem = (v) => {
  const all = Object.values(v), three = [v.imps, v.clicks, v.rate];
  if (all.some(Number.isNaN)) return "Enter numbers only.";
  if (all.some((n) => n < 0)) return "Enter numbers of zero or more.";
  if (Math.max(...all) > MAX) return "Enter numbers of at most 1 billion.";
  if ([v.imps, v.clicks, v.orders].some((n) => n !== null && !Number.isInteger(n))) return "Enter impressions, clicks and orders as whole numbers.";
  const filled = three.filter((n) => n !== null).length;
  if (filled < 2) return "Enter two of impressions, clicks and CTR to get the third.";
  if (filled > 2) return "Leave one of impressions, clicks and CTR empty to work it out.";
  if (v.imps === 0) return "Enter impressions above zero.";
  if (v.imps !== null && v.clicks > v.imps) return "Clicks cannot be above impressions. Check that both cover the same placement and the same dates.";
  if (v.rate > 100) return "Enter a CTR of at most 100%.";
  if (v.rate > 0 && v.rate < 0.000001) return "Enter a CTR of 0 or at least 0.000001%.";
  if (v.orders * v.aov > MAX) return "Enter orders and order value that multiply to at most $1 billion.";
  if (v.imps === null && (v.clicks === 0 || v.rate === 0)) return "Enter clicks and a CTR above zero to get impressions.";
  if (v.imps === null && v.clicks / v.rate * 100 > MAX) return "That CTR is too low to work out impressions. Enter a higher one.";
  return "";
};
const calc = () => {
  const get = (k) => { const i = f.elements[k]; return i.validity.badInput ? NaN : i.value === "" ? null : +i.value; };
  const v = Object.fromEntries(["imps", "clicks", "rate", "cost", "orders", "aov"].map((k) => [k, get(k)]));
  const show = (...x) => { out.innerHTML = ["CTR", "Clicks", "Impressions", "Cost per click", "Revenue per 1,000 impressions"].map((n, i) => `<div><span class="dim">${n}</span><b>${x[i]}</b></div>`).join(""); };
  const msg = problem(v);
  if (msg) {
    show("No data", "No data", "No data", "No data", "No data");
    read.textContent = msg;
    return;
  }
  const r = v.rate ?? v.clicks / v.imps * 100;
  const k = v.clicks ?? +(v.imps * v.rate / 100).toPrecision(12);
  const i = v.imps ?? +(v.clicks / v.rate * 100).toPrecision(12);
  const rpm = v.orders !== null && v.aov !== null ? usd(v.orders * v.aov / i * 1000) : v.orders === null ? "Add orders" : "Add order value";
  show(pct(r), num(k), num(i), v.cost === null ? "Add cost" : k > 0 ? usd(v.cost / k) : "No clicks", rpm);
  read.textContent = `${num(k)} ${k === 1 ? "click" : "clicks"} from ${num(i)} ${i === 1 ? "impression" : "impressions"} is a CTR of ${pct(r)}.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
