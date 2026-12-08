import "@fontsource/newsreader/400.css";
import "@fontsource/newsreader/600.css";
import "@fontsource/ibm-plex-mono/400.css";
import "./style.css";
import { motionPreference } from "./lib/motion";

document.documentElement.dataset.motion = motionPreference(window);

const input = document.querySelector<HTMLTextAreaElement>("#input");
const stat = document.querySelector<HTMLParagraphElement>("#stat");
if (input && stat) {
  const update = () => {
    stat.textContent = `${new TextEncoder().encode(input.value).length} bytes`;
  };
  input.addEventListener("input", update);
  update();
}
