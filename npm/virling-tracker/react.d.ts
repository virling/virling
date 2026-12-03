import type { VirlingOptions } from "./index.js";

export type { VirlingOptions } from "./index.js";
export { consent, identify, track, visitorId } from "./index.js";

/** Adds the Virling script once and renders nothing. Place it near the root of the app. */
export function Virling(props: VirlingOptions): null;
