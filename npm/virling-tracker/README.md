# virling-tracker

Add the [Virling](https://virling.com?utm_source=npm&utm_medium=readme) tracking script from your bundle, send goals and identify visitors, with TypeScript types and a React component. No dependencies. Every function does nothing during server rendering.

```sh
npm install virling-tracker
```

## Any framework

```js
import { init, track, identify, visitorId } from "virling-tracker";

init({ site: "yourdomain.com" });

track("signup");                  // a goal
await identify("ann@example.com"); // match payments without a visitor ID by email
const vid = visitorId();           // pass into checkout
```

`init()` adds the script once, so route changes in single-page apps are tracked on their own. Calls made before it loads are queued.

## React

Render the component once near the root:

```jsx
import { Virling, track } from "virling-tracker/react";

export default function App({ children }) {
  return (
    <>
      <Virling site="yourdomain.com" />
      {children}
    </>
  );
}
```

## Options

| Option | What it does |
| --- | --- |
| `site` | Required. The site's domain as added to Virling. |
| `src` | Script address. Default `https://app.virling.com/v.js`. When you self-host, use `https://stats.example.com/v.js`. |
| `api` | Full URL to send events to. Default `/api/event` on the host of `src`. |
| `cookieless` | Never set the `virling_vid` cookie. |
| `respectGpc` | Send nothing when the browser sends Global Privacy Control. |
| `dev` | Also track on `localhost`. |

`consent()` sets the cookie on a site set to Until consent. `identify()` sends nothing when the script does not track, such as on `localhost` without `dev`.

Docs: https://docs.virling.com/reference/script.html. Hosted, with a 14-day free trial: https://app.virling.com.
