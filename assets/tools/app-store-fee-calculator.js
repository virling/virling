const f = document.getElementById("fees"), out = document.getElementById("fees-out"), sum = document.getElementById("fees-sum");
const S = { apple: "App Store", google: "Google Play" }, R = { std: 30, low: 15 };
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = (pick) => {
  if (pick) f.rate.value = R[document.getElementById("tier").dataset.value];
  const price = +f.price.value, sales = +f.sales.value, rate = +f.rate.value;
  const rows = [[`${S[document.getElementById("store").dataset.value]} (${rate}%)`, price * rate / 100], ["Web checkout", price * +f.webpct.value / 100 + +f.webfix.value]];
  out.innerHTML = rows.map(([name, fee]) => `<tr><th scope="row">${name}</th><td>${usd(fee)}</td><td>${usd(price - fee)}</td><td>${usd(fee * sales)}</td><td>${usd((price - fee) * sales)}</td></tr>`).join("");
  const gap = (rows[0][1] - rows[1][1]) * sales;
  sum.textContent = gap >= 0 ? `The web checkout keeps ${usd(gap)} more a month.` : `The store keeps ${usd(-gap)} more a month.`;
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
    calc(true);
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
f.addEventListener("input", () => calc());
calc();
