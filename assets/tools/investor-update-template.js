const f = document.getElementById("iu-form"), km = document.querySelector("#iu-km tbody"), ch = document.querySelector("#iu-ch tbody"), msg = document.getElementById("iu-status"), out = document.getElementById("iu-out");
const fill = (i) => i.value.trim() || "[" + (i.closest("table") ? i.getAttribute("aria-label") : i.placeholder) + "]";
const list = (id) => [...document.querySelectorAll(`#${id} input`)].map(fill);
const rows = (tb, ks) => [...tb.querySelectorAll("tr")].filter((tr) => tr.querySelector("[data-k=name]").value.trim()).map((tr) => ({ money: tr.hasAttribute("data-money"), ...Object.fromEntries(ks.map((k) => [k, tr.querySelector(`[data-k=${k}]`)])) }));
const doc = () => {
  const cur = f.cur.value.trim(), money = (v) => (/^-?[\d.,]+$/.test(v) && cur ? (cur.length > 1 ? v + " " + cur : cur + v) : v);
  const title = "Investor update: " + fill(f.co) + ", " + fill(f.month);
  document.getElementById("iu-title").textContent = title;
  const m = rows(km, ["name", "val", "chg"]).map((r) => [r.name.value.trim(), r.money ? money(fill(r.val)) : fill(r.val), fill(r.chg)]);
  const c = rows(ch, ["name", "cust", "rev", "chg"]).map((r) => [r.name.value.trim(), fill(r.cust), money(fill(r.rev)), fill(r.chg)]);
  return { title, m, c, s: [["Highlights", list("iu-hl")], ["What worked", list("iu-ww")], ["What did not work", list("iu-wn")], ["Asks", list("iu-ask")]] };
};
const md = () => {
  const d = doc(), tbl = (h, rs) => ["| " + h.join(" | ") + " |", "|" + h.map((_, i) => (i ? " ---: |" : " --- |")).join(""), ...rs.map((r) => "| " + r.map((x) => x.replace(/\|/g, "\\|")).join(" | ") + " |")].join("\n");
  const sec = ([h, xs]) => "## " + h + "\n\n" + xs.map((x) => "- " + x).join("\n");
  return ["# " + d.title, sec(d.s[0]), "## Key metrics\n\n" + tbl(["Metric", "This month", "Change from last month"], d.m), "## Revenue by acquisition channel\n\n" + tbl(["Channel", "New customers", "Revenue", "Change"], d.c), ...d.s.slice(1).map(sec)].join("\n\n") + "\n";
};
const text = () => {
  const d = doc(), sec = ([h, xs]) => h + "\n" + xs.map((x, i) => i + 1 + ". " + x).join("\n");
  return [d.title, sec(d.s[0]), "Key metrics\n" + d.m.map((r) => `${r[0]}: ${r[1]} (${r[2]} from last month)`).join("\n"), "Revenue by acquisition channel\n" + d.c.map((r) => `${r[0]}: ${r[2]} from ${r[1]} new customers (${r[3]})`).join("\n"), ...d.s.slice(1).map(sec)].join("\n\n") + "\n";
};
const copyBtn = (id, get, label) => { const b = document.getElementById(id); b.addEventListener("click", async () => { const t = get(); try { await navigator.clipboard.writeText(t); out.hidden = true; msg.textContent = ""; b.textContent = "Copied"; } catch { out.value = t; out.hidden = false; out.select(); msg.textContent = "Copy is blocked here; select the text below and copy it."; } setTimeout(() => (b.textContent = label), 1500); }); };
copyBtn("iu-md", md, "Copy as Markdown");
copyBtn("iu-text", text, "Copy as plain text");
document.getElementById("iu-add").addEventListener("click", () => { const tr = ch.lastElementChild.cloneNode(true); tr.querySelectorAll("input").forEach((i) => (i.value = "")); ch.append(tr); tr.querySelector("input").focus(); });
document.querySelector(".iu").addEventListener("input", () => { doc(); out.hidden = true; });
doc();
