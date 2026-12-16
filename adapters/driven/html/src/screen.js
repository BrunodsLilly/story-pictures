"use strict";
const main = document.querySelector("main");
const pages = main.children.length;
const button = (id) => document.getElementById(id);
const calm = matchMedia("(prefers-reduced-motion: reduce)");

// The page on show, or the one it is turning to.
let page = 0;
let turning = false;
const away = () => Math.abs(main.scrollLeft - page * main.clientWidth) > 2;
const show = () => {
  button("place").textContent = `${page + 1} / ${pages}`;
  button("back").disabled = page === 0;
  button("next").disabled = page === pages - 1;
};
const turn = (to, behavior = calm.matches ? "instant" : "smooth") => {
  page = Math.max(0, Math.min(pages - 1, to));
  turning = away();
  main.scrollTo({ left: page * main.clientWidth, behavior });
  show();
};
button("back").onclick = () => turn(page - 1);
button("next").onclick = () => turn(page + 1);

// A swipe takes over from a turn, and counts once it has come to rest.
for (const touch of ["pointerdown", "touchstart", "wheel"]) {
  main.addEventListener(touch, () => (turning = false), { passive: true });
}
let resting;
main.addEventListener("scroll", () => {
  clearTimeout(resting);
  if (turning) {
    turning = away();
    return;
  }
  resting = setTimeout(() => {
    page = Math.round(main.scrollLeft / main.clientWidth);
    show();
  }, 120);
});
// Turning the phone keeps the page.
addEventListener("resize", () => turn(page, "instant"));

const read = (lines) => main.children[page].querySelector(".words")?.scrollBy({ top: lines * 60 });
const keys = {
  ArrowRight: () => turn(page + 1),
  PageDown: () => turn(page + 1),
  ArrowLeft: () => turn(page - 1),
  PageUp: () => turn(page - 1),
  Home: () => turn(0),
  End: () => turn(pages - 1),
  ArrowDown: () => read(1),
  ArrowUp: () => read(-1),
};
addEventListener("keydown", (event) => {
  if (event.altKey || event.ctrlKey || event.metaKey || !Object.hasOwn(keys, event.key)) return;
  event.preventDefault();
  keys[event.key]();
});

const sizes = [0.85, 1, 1.2, 1.45, 1.75, 2.1];
const saved = "story-pictures-text-size";
let size = 1;
// Some browsers keep nothing for a file opened from disk.
try {
  const last = Number(localStorage.getItem(saved) ?? size);
  if (last in sizes) size = last;
} catch {}
const resize = (by) => {
  size = Math.max(0, Math.min(sizes.length - 1, size + by));
  document.documentElement.style.setProperty("--text", sizes[size]);
  button("smaller").disabled = size === 0;
  button("larger").disabled = size === sizes.length - 1;
  try {
    localStorage.setItem(saved, size);
  } catch {}
};
button("smaller").onclick = () => resize(-1);
button("larger").onclick = () => resize(1);

resize(0);
show();
document.querySelector("nav").hidden = false;
