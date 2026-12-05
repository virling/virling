const f = document.getElementById("aff"), out = document.getElementById("aff-out"), model = document.getElementById("model");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pct = (n) => +(n * 100).toFixed(1) + "%";
const calc = () => {
  const rec = model.dataset.value === "rec";
  document.getElementById("price-label").textContent = rec ? "Monthly price ($)" : "Sale price ($)";
  document.getElementById("stay-field").style.display = document.getElementById("paid-field").style.display = rec ? "" : "none";
  const p = Math.max(+f.price.value, 0), m = Math.min(Math.max(+f.margin.value, 0), 100) / 100, c = Math.max(+f.rate.value, 0) / 100;
  const stay = rec ? Math.max(+f.stay.value, 0) : 1, n = rec && f.paid.value.trim() !== "" ? Math.min(Math.max(+f.paid.value, 0), stay) : stay;
  const each = p * c, total = each * n, gross = p * m * stay;
  out.innerHTML = [
    [rec ? "Payout per payment" : "Payout per sale", p > 0 ? usd(each) : "No data"],
    ["Payout over customer lifetime", p > 0 && stay > 0 ? usd(total) : "No data"],
    ["Gross profit left after commission", p > 0 && stay > 0 ? usd(gross - total) : "No data"],
    ["Highest break-even commission", p <= 0 || stay <= 0 ? "No data" : n <= 0 ? "No commission paid" : pct(m * stay / n)],
  ].map(([k, x]) => `<div><span class="dim">${k}</span><b>${x}</b></div>`).join("");
};
for (const box of document.querySelectorAll("[data-select]")) {
  const btn = box.querySelector("button"), menu = box.querySelector("ul"), items = [...menu.children];
  const mark = (el) => { items.forEach((i) => i.classList.toggle("on", i === el)); menu.setAttribute("aria-activedescendant", el.id = btn.id + "-" + el.dataset.value); };
  const show = (open) => {
    menu.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
    if (open) { mark(items.find((i) => i.getAttribute("aria-selected") === "true")); menu.focus(); }
  };
  const pick = (el) => {
    items.forEach((i) => i.setAttribute("aria-selected", String(i === el)));
    btn.dataset.value = el.dataset.value;
    btn.querySelector("span").textContent = el.textContent;
    show(false);
    btn.focus();
    calc();
  };
  btn.addEventListener("click", () => show(menu.hidden));
  btn.addEventListener("keydown", (e) => { if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); show(true); } });
  items.forEach((i) => { i.addEventListener("click", () => pick(i)); i.addEventListener("mousemove", () => mark(i)); });
  menu.addEventListener("keydown", (e) => {
    const at = items.findIndex((i) => i.classList.contains("on"));
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); mark(items[(at + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]); }
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pick(items[at]); }
    else if (e.key === "Escape" || e.key === "Tab") { show(false); btn.focus(); }
  });
  document.addEventListener("click", (e) => { if (!menu.hidden && !box.contains(e.target)) show(false); });
}
f.addEventListener("input", calc);
f.addEventListener("submit", (e) => e.preventDefault());
calc();
