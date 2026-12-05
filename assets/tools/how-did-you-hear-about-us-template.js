const f = document.getElementById("hd");
const text = (k) => f.q.value.trim() + "\n" + f[k].value.split("\n").map((s) => s.trim()).filter(Boolean).map((s) => "- " + s).join("\n") + "\n";
const render = () => { for (const k of ["saas", "store"]) document.getElementById("hd-" + k).textContent = text(k); };
for (const k of ["saas", "store"]) {
  const b = document.getElementById("hd-copy-" + k), label = b.textContent;
  b.addEventListener("click", async () => { await navigator.clipboard.writeText(text(k)); b.textContent = "Copied"; setTimeout(() => (b.textContent = label), 1500); });
}
f.addEventListener("input", render);
render();
