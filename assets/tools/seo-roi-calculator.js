const f = document.getElementById("seo"), out = document.getElementById("seo-out"), model = document.getElementById("model");
const usd = (n) => (Math.round(n) < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { maximumFractionDigits: 0 });
const pct = (n) => (n * 100).toLocaleString("en-US", { maximumFractionDigits: 1 }) + "%";
const num = (n) => n.toLocaleString("en-US", { maximumFractionDigits: 1 });
const months = (n) => (n < 10 ? +n.toFixed(1) : Math.round(n).toLocaleString("en-US")) + (n === 1 ? " month" : " months");
const calc = () => {
  const rec = model.dataset.value === "rec";
  document.getElementById("arpc-label").textContent = rec ? "Average revenue per customer per month ($)" : "Average revenue per customer ($)";
  document.getElementById("stay-field").style.display = rec ? "" : "none";
  const v = Math.max(+f.visits.value || 0, 0), r = Math.min(Math.max(+f.rate.value || 0, 0), 100) / 100, a = Math.max(+f.arpc.value || 0, 0), c = Math.max(+f.cost.value || 0, 0);
  const stay = rec ? Math.max(+f.stay.value || 0, 0) : 1, n = v * r, rev = n * a * stay;
  let be = "No data";
  if (c > 0 && n > 0 && a > 0 && stay > 0) {
    if (!rec) be = rev >= c ? "Within the month" : "Never at these numbers";
    else be = c / (n * a) <= stay ? months(c / (n * a)) : "Never at these numbers";
  }
  out.innerHTML = [
    ["Customers from organic search per month", v > 0 && r > 0 ? num(n) : "No data"],
    [rec ? "Revenue from a month's organic customers" : "Revenue from organic search per month", n > 0 && a > 0 && stay > 0 ? usd(rev) : "No data"],
    ["SEO ROI", c > 0 ? pct((rev - c) / c) : "No data"],
    ["Months to break even", be],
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
