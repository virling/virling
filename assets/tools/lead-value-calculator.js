const f = document.getElementById("lvc"), out = document.getElementById("lvc-out");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const l = +f.elements.leads.value, r = +f.elements.rate.value / 100, v = +f.elements.rev.value;
  const per = r * v, cust = l * r;
  const rows = [
    ["New customers per month", cust.toLocaleString("en-US", { maximumFractionDigits: 1 })],
    ["First-year revenue from a month of leads", usd(cust * v)],
    ["Value per lead", usd(per)],
    ["Most you can pay per lead to break even", usd(per)],
  ];
  out.innerHTML = rows.map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
