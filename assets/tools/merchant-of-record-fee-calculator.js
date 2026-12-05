const f = document.getElementById("fees"), out = document.getElementById("fees-out");
const P = [["Paddle", "paddle"], ["Lemon Squeezy", "lemonsqueezy"], ["Polar", "polar"], ["Creem", "creem"], ["Dodo Payments", "dodo"]];
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const calc = () => {
  const rev = +f.rev.value, aov = +f.aov.value, intl = Math.min(+f.intl.value, 100) / 100, sub = document.getElementById("kind").dataset.value === "sub";
  const orders = aov > 0 ? rev / aov : 0, v = (k, n) => +f[k + "-" + n].value;
  out.innerHTML = P.map(([name, k]) => {
    const fees = orders * (aov * (v(k, "pct") + v(k, "intl") * intl + (sub ? v(k, "sub") : 0)) / 100 + v(k, "fix"));
    return `<tr><th scope="row"><img src="/assets/icons/${k}.svg" width="16" height="16" alt="" style="vertical-align:-3px;margin-right:6px">${name}</th><td>${usd(fees)}</td><td>${rev > 0 ? (fees / rev * 100).toFixed(1) + "%" : "No data"}</td><td>${usd(rev - fees)}</td></tr>`;
  }).join("");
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
calc();
