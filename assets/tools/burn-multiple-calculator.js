const f = document.getElementById("burn"), out = document.getElementById("burn-out"), read = document.getElementById("burn-read");
const usd = (n) => { const a = Math.abs(n), d = a < 100 ? 2 : 0; return (n < 0 ? "-$" : "$") + a.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d }); };
const calc = () => {
  const b = +f.burn.value, a = +f.arr.value, ok = a > 0 && f.burn.value !== "", m = b / a;
  const rows = [];
  rows.push(["Burn multiple", ok ? m.toFixed(2) + "x" : "No data"]);
  rows.push(["Net new ARR per $1 burned", ok && b > 0 ? usd(a / b) : "No data"]);
  rows.push(["Cash burned to add $100,000 of ARR", ok ? usd(m * 100000) : "No data"]);
  out.innerHTML = rows.map(([n, x]) => `<div><span class="dim">${n}</span><b>${x}</b></div>`).join("");
  read.textContent = f.burn.value === "" || f.arr.value === "" ? "Enter net burn and net new ARR for the same period to see the burn multiple."
    : a <= 0 ? "ARR did not grow in this period, so the cash burned bought no net new ARR."
    : b <= 0 ? "The company was cash flow positive in this period, so ARR grew without burning cash."
    : `The company burned ${usd(m)} of cash for each $1 of net new ARR.`;
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
