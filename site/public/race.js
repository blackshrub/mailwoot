// The bars take as many seconds as each engine took milliseconds.
const lanes = document.getElementById("lanes"), clock = document.getElementById("clock"), last = 9.65;
const still = matchMedia("(prefers-reduced-motion: reduce)");
let turn = 0;
function run() {
  if (still.matches) return;
  const mine = ++turn, start = performance.now();
  lanes.classList.remove("run");
  void lanes.offsetWidth;
  lanes.classList.add("run");
  const tick = now => {
    if (mine !== turn) return;
    const at = Math.min(last, Math.max(0, now - start) / 1000);
    clock.textContent = at.toFixed(2);
    if (at < last) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}
document.getElementById("again").addEventListener("click", run);

// The dot that is closest to the pointer tells whose it is.
const chart = document.getElementById("lead"), tip = document.getElementById("tip");
let near = null;
function point(event) {
  let best = 26, found = null;
  for (const dot of chart.querySelectorAll("circle")) {
    const box = dot.getBoundingClientRect(), far = Math.hypot(box.x + box.width / 2 - event.clientX, box.y + box.height / 2 - event.clientY);
    if (box.width && far < best) { best = far; found = dot; }
  }
  if (found === near) return;
  near?.classList.remove("near");
  near = found;
  tip.hidden = !near;
  if (!near) return;
  near.classList.add("near");
  tip.textContent = near.dataset.tip;
  const box = near.getBoundingClientRect(), all = chart.getBoundingClientRect(), half = tip.offsetWidth / 2;
  tip.style.left = `${Math.min(all.width - half, Math.max(half, box.x + box.width / 2 - all.x))}px`;
  tip.style.top = `${box.y - all.y}px`;
}
for (const kind of ["pointermove", "pointerdown", "pointerleave"]) chart.addEventListener(kind, point);

// Without this script the answer simply stands there.
const pair = document.getElementById("pair"), told = document.getElementById("told"), answer = told.textContent;
pair.classList.add("asks");
told.textContent = "Press the one that you think is false.";
pair.addEventListener("click", event => {
  const chosen = event.target.closest("button");
  if (!chosen) return;
  pair.classList.remove("asks");
  told.textContent = chosen.dataset.is === "false" ? answer.replace("The second one.", "Well spotted.") : answer.replace("The second one.", "That one is ours. The other is false.").replace("its name", "that name");
});
new IntersectionObserver((seen, watch) => {
  if (seen.some(one => one.isIntersecting)) { watch.disconnect(); run(); }
}, { threshold: .5 }).observe(lanes);
