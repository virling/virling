const f = document.getElementById("epc"), out = document.getElementById("epc-out"), mode = document.getElementById("mode");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const pct = (n) => +(n * 100).toFixed(2) + "%";
const calc = () => {
  const tot = mode.dataset.value === "total";
  document.getElementById("aov-field").style.display = document.getElementById("rate-field").style.display = tot ? "none" : "";
  document.getElementById("total-field").style.display = tot ? "" : "none";
  const clicks = Math.max(+f.clicks.value, 0), sales = Math.max(+f.sales.value, 0);
  const earn = tot ? Math.max(+f.total.value, 0) : sales * Math.max(+f.aov.value, 0) * Math.max(+f.rate.value, 0) / 100;
  out.innerHTML = [
    ["EPC (earnings per click)", clicks > 0 ? usd(earn / clicks) : "No data"],
    ["Earnings per 100 clicks", clicks > 0 ? usd(earn / clicks * 100) : "No data"],
    ["Conversion rate", clicks > 0 ? pct(sales / clicks) : "No data"],
    ["Total earnings", usd(earn)],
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
