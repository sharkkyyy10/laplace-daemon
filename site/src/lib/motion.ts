/** "off" when the visitor asked the system to reduce motion, otherwise "on". */
export function motionPreference(w: Pick<Window, "matchMedia">): "on" | "off" {
  return w.matchMedia("(prefers-reduced-motion: reduce)").matches ? "off" : "on";
}
