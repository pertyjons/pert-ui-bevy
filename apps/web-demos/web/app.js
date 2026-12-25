import init, { start } from "./pkg/pert_ui_bevy_web_demos.js";

const status = document.getElementById("status");
const query = new URLSearchParams(location.search);
const demo = query.get("demo") ?? "farseed";
// The number of a star system, so that a link can lead to it.
const seed = /^\d{1,6}$/.test(query.get("seed") ?? "") ? Number(query.get("seed")) : undefined;
document.querySelector(`nav a[href="?demo=${CSS.escape(demo)}"]`)?.setAttribute("aria-current", "page");

async function font(name) {
  const response = await fetch(`./fonts/${name}`);
  if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

try {
  const [sans, mono] = await Promise.all([font("NotoSans.ttf"), font("NotoSansMono.ttf"), init()]);
  start(demo, "#demo", sans, mono, seed);
  status.textContent = "";
} catch (error) {
  console.error(error);
  status.textContent = `Could not start the demo: ${error.message ?? error}`;
}
