import { useEffect } from "react";
import { init } from "./index.js";

export { consent, identify, track, visitorId } from "./index.js";

// Render once near the root; the script then tracks route changes on its own.
export function Virling(props) {
  useEffect(() => init(props), []);
  return null;
}
