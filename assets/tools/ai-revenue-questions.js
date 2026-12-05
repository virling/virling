const qs = [...document.querySelectorAll("#qs .q")].map((q) => q.textContent);
const flash = (b, t) => { b.textContent = "Copied"; setTimeout(() => (b.textContent = t), 1500); };
document.querySelectorAll("[data-copy]").forEach((b) => b.addEventListener("click", async () => { await navigator.clipboard.writeText(b.parentNode.querySelector(".q").textContent); flash(b, "Copy"); }));
const all = document.getElementById("q-all");
all.addEventListener("click", async () => { await navigator.clipboard.writeText(qs.join("\n") + "\n"); flash(all, "Copy all questions"); });
