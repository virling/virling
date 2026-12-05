const f = document.getElementById("ref"), out = document.getElementById("ref-out"), be = document.getElementById("ref-be");
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const calc = () => {
  const n = +f.cust.value, s = +f.share.value / 100, r = +f.per.value, c = +f.conv.value / 100, g = +f.give.value, h = +f.get.value, v = +f.value.value;
  const ok = n >= 0 && s >= 0 && s <= 1 && r >= 0 && c >= 0 && c <= 1 && g >= 0 && h >= 0 && v >= 0;
  const cust = n * s * r * c, each = g + h, cost = cust * each;
  out.innerHTML = [
    ["Referred customers per month", ok ? num(cust) : "No data"],
    ["Reward cost per month", ok ? usd(cost) : "No data"],
    ["Cost per referred customer", ok ? usd(each) : "No data"],
    ["Value of referred customers", ok ? usd(cust * v) : "No data"],
    ["ROI", ok && cost > 0 ? pct((cust * v - cost) / cost) : "No data"],
  ].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
  be.textContent = !ok ? "Enter numbers in every field to see the break-even reward."
    : v <= 0 ? "Enter a customer value to see the highest reward that breaks even."
    : `You can pay up to ${usd(v)} in rewards per referred customer, both sides together, before the program loses money. Keeping the ${usd(h)} reward to the new customer, the referrer reward can go up to ${usd(Math.max(v - h, 0))}. Your current ${usd(each)} in rewards ${each <= v ? "leaves " + usd(v - each) + " per referred customer" : "is " + usd(each - v) + " over break-even"}.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
