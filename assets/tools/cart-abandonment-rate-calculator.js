const f = document.getElementById("cart"), sum = document.getElementById("cart-sum");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pct = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const calc = () => {
  const c = +f.elements.carts.value, o = +f.elements.orders.value, v = f.elements.aov.value === "" ? NaN : +f.elements.aov.value;
  const ok = c > 0 && o >= 0 && o <= c, left = c - o;
  sum.innerHTML = [
    ["Cart abandonment rate", ok ? pct((left / c) * 100) : "No data"],
    ["Abandoned carts", ok ? left.toLocaleString("en-US") : "No data"],
    ["Carts that became orders", ok ? pct((o / c) * 100) : "No data"],
    ["Revenue left in carts", ok && v >= 0 ? usd(left * v) : "No data"],
  ].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("") + (o > c ? '<p class="fine-note" style="grid-column:1/-1">Orders are higher than carts. Check that both cover the same period and the same definition of a cart.</p>' : "");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
