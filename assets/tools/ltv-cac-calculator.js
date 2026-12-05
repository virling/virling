const f = document.getElementById("ltv"), list = document.getElementById("ltv-rows"), out = document.getElementById("ltv-out");
const usd = (n) => "$" + n.toLocaleString("en-US", { minimumFractionDigits: n < 100 ? 2 : 0, maximumFractionDigits: n < 100 ? 2 : 0 });
const months = (n) => (n < 10 ? n.toFixed(1) : Math.round(n).toLocaleString("en-US")) + " months";
const fields = [["name", "Channel", "text"], ["spend", "Channel spend ($)", "number"], ["customers", "New customers", "number"], ["mrr", "Monthly revenue per customer ($)", "number"], ["life", "Months a customer stays", "number"]];
const add = (v) => {
  const row = document.createElement("div");
  row.className = "tool-form card";
  row.style.padding = "16px";
  for (const [k, t, type] of fields) {
    const l = document.createElement("label"), i = document.createElement("input");
    if (k === "name") l.className = "wide";
    i.name = k; i.type = type; i.value = v[k] ?? "";
    if (type === "number") { i.min = "0"; i.step = "any"; }
    l.append(t, i);
    row.append(l);
  }
  const rm = document.createElement("button");
  rm.className = "btn sm light"; rm.type = "button"; rm.textContent = "Remove channel"; rm.style.justifySelf = "start";
  rm.addEventListener("click", () => { row.remove(); calc(); });
  row.append(rm);
  row.addEventListener("input", calc);
  list.append(row);
};
const line = (name, ltv, cac, gp) => {
  const tr = document.createElement("tr"), th = document.createElement("th");
  th.scope = "row"; th.textContent = name;
  tr.append(th);
  for (const x of [ltv > 0 ? usd(ltv) : "No data", cac > 0 ? usd(cac) : "No data", ltv > 0 && cac > 0 ? (ltv / cac).toFixed(1) : "No data", cac > 0 && gp > 0 ? months(cac / gp) : "No data"]) {
    const td = document.createElement("td");
    td.textContent = x;
    tr.append(td);
  }
  return tr;
};
const calc = () => {
  const m = Math.min(+f.margin.value, 100) / 100;
  let spend = 0, cust = 0, ltvSum = 0, gpSum = 0;
  const rows = [];
  for (const r of list.children) {
    const s = +r.querySelector("[name=spend]").value, c = +r.querySelector("[name=customers]").value;
    const gp = +r.querySelector("[name=mrr]").value * m, ltv = gp * +r.querySelector("[name=life]").value;
    rows.push(line(r.querySelector("[name=name]").value.trim() || "Unnamed channel", ltv, c > 0 ? s / c : 0, gp));
    spend += s; cust += c; ltvSum += ltv * c; gpSum += gp * c;
  }
  if (rows.length > 1) rows.push(line("All channels", cust > 0 ? ltvSum / cust : 0, cust > 0 ? spend / cust : 0, cust > 0 ? gpSum / cust : 0));
  out.replaceChildren(...rows);
};
document.getElementById("ltv-add").addEventListener("click", () => { add({}); calc(); });
f.addEventListener("input", calc);
add({ name: "Paid search", spend: 3000, customers: 10, mrr: 50, life: 24 });
add({ name: "Newsletter sponsorship", spend: 1200, customers: 8, mrr: 40, life: 18 });
calc();
