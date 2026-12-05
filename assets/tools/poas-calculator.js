const f = document.getElementById("poas"), out = document.getElementById("poas-out"), read = document.getElementById("poas-read"), mode = document.getElementById("mode");
const usd = (n) => (n < 0 ? "-$" : "$") + Math.abs(n).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const x = (n) => n.toFixed(2) + "x (" + Math.round(n * 100).toLocaleString("en-US") + "%)";
const calc = () => {
  const byM = mode.dataset.value === "margin";
  document.getElementById("cost-field").style.display = byM ? "none" : "";
  document.getElementById("margin-field").style.display = byM ? "" : "none";
  const [s, r, c, mp, fp, sh, rf] = ["spend", "rev", "cost", "margin", "fees", "ship", "refunds"].map((k) => +f[k].value || 0);
  const show = (rows, msg) => { out.innerHTML = rows.map(([k, v]) => `<div><span class="dim">${k}</span><b>${v}</b></div>`).join(""); read.textContent = msg; };
  const none = (msg) => show([["POAS", "No result"], ["ROAS", "No result"], ["Gross profit from ads", "No result"], ["Break-even ROAS", "No result"]], msg);
  if ([s, r, c, mp, fp, sh, rf].some((v) => v < 0)) return none("Use amounts of 0 or more.");
  if (byM && mp > 100) return none("A gross margin cannot be over 100%. If you know the markup instead, convert it: margin = markup / (100 + markup) x 100.");
  if (fp > 100) return none("Payment fees cannot be more than 100% of revenue.");
  if (rf > r) return none("Refunds are larger than revenue. Use only the refunds on the orders these ads brought.");
  if (r <= 0 && s <= 0) return none("Enter your ad spend and the revenue from those ads.");
  const net = r - rf, cogs = byM ? net * (1 - mp / 100) : c, fee = r * fp / 100, gp = net - cogs - fee - sh, p = gp - s;
  const parts = `Gross profit = ${usd(r)} revenue - ${usd(rf)} refunds - ${usd(cogs)} product cost - ${usd(fee)} fees - ${usd(sh)} shipping = ${usd(gp)}.`;
  const be = gp > 0 && r > 0 ? x(r / gp) : "Never";
  if (s <= 0) return show([["POAS", "Add ad spend"], ["ROAS", "Add ad spend"], ["Gross profit from ads", usd(gp)], ["Break-even ROAS", be]], `${parts} With no ad spend there is no POAS or ROAS to work out.`);
  const rows = [["POAS", x(gp / s)], ["ROAS", x(r / s)], ["Gross profit from ads", usd(gp)], ["Break-even ROAS", be]];
  let msg = `${parts} POAS = ${usd(gp)} / ${usd(s)} ad spend = ${(gp / s).toFixed(2)}.`;
  if (gp < 0) msg += ` Loss: the orders lose ${usd(-gp)} before ad spend, so the ads lost ${usd(-p)} and no ROAS can break even.`;
  else if (p < 0) msg += ` Loss: gross profit did not cover the ad spend, so the ads lost ${usd(-p)}. POAS has to reach 1.00 to break even.`;
  else msg += ` The ads made ${usd(p)} after ad spend.`;
  show(rows, msg);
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
