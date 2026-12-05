const f = document.getElementById("goal"), out = document.getElementById("goal-out"), how = document.getElementById("goal-how");
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 2 });
const usd = (n) => "$" + num(n);
const calc = () => {
  const goal = +f.elements.goal.value, aov = +f.elements.aov.value, cr = +f.elements.cr.value / 100;
  const rep = Math.min(Math.max(+f.elements.rep.value, 0), 100) / 100;
  const orders = goal > 0 && aov > 0 ? Math.ceil(goal / aov - 1e-9) : null;
  const buyers = orders === null ? null : Math.ceil(orders * (1 - rep) - 1e-9);
  const visitors = orders === null || !(cr > 0) || cr > 1 ? null : Math.ceil(orders / cr - 1e-9);
  out.innerHTML = [["Orders needed per month", orders], ["New buyers needed", buyers], ["Visitors needed", visitors]].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x === null ? "No data" : num(x)}</b></div>`).join("");
  how.textContent = orders === null ? "Enter a revenue goal and an average order value." :
    `${usd(goal)} / ${usd(aov)} = ${num(orders)} orders. ${num(orders)} x ${num(100 - rep * 100)}% from new buyers = ${num(buyers)} new buyers.` +
    (visitors === null ? " Enter a conversion rate between 0 and 100% to see visitors." : ` ${num(orders)} / ${num(cr * 100)}% = ${num(visitors)} visitors.`);
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
