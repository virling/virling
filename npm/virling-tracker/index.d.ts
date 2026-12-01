export interface VirlingOptions {
  /** The site's domain as added to Virling, such as "yourdomain.com". */
  site: string;
  /** Script address. Default: "https://app.virling.com/v.js". Use your own server's /v.js when you self-host. */
  src?: string;
  /** Full URL to send events to. Default: /api/event on the host of src. */
  api?: string;
  /** Never set the virling_vid cookie. */
  cookieless?: boolean;
  /** Send nothing when the browser sends Global Privacy Control. */
  respectGpc?: boolean;
  /** Also track on localhost. */
  dev?: boolean;
}

/** Adds the Virling script to the page once. Later calls are ignored. */
export function init(options: VirlingOptions): void;
/** Sends a goal, such as "signup". Calls made before the script loads are queued. */
export function track(goal: string): void;
/** Sends the visitor's email as an identify event, so a payment without a visitor ID is matched by email. Needs init(). */
export function identify(email: string): Promise<void>;
/** On a site set to Until consent, sets the virling_vid cookie. */
export function consent(): void;
/** The visitor ID to pass into checkout, or null before the script loads or in cookieless mode. */
export function visitorId(): string | null;
