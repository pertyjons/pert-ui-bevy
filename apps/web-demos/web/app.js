import init, { start } from "./pkg/pert_ui_bevy_web_demos.js";

const status = document.getElementById("status");
const demo = new URLSearchParams(location.search).get("demo") ?? "standalone";
document.querySelector(`nav a[href="?demo=${CSS.escape(demo)}"]`)?.setAttribute("aria-current", "page");

async function font(name) {
  const response = await fetch(`./fonts/${name}`);
  if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

try {
  const [sans, mono] = await Promise.all([font("NotoSans.ttf"), font("NotoSansMono.ttf"), init()]);
  start(demo, "#demo", sans, mono);
  status.textContent = "";
} catch (error) {
  console.error(error);
  status.textContent = `Could not start the demo: ${error.message ?? error}`;
}
