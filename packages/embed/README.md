# @nosvibebot/embed

For the page of a [tool](../../docs/TOOL_API.md) that NosVibeBOT shows inside its window
(`ui.embed`, [docs/EMBEDDING.md](../../docs/EMBEDDING.md)): NosVibeBOT's theme on the page,
and a title, a badge and toasts in the window. One file of JavaScript, no dependencies.

Copy [`src/embed.js`](src/embed.js) next to your page (and [`src/embed.d.ts`](src/embed.d.ts)
for its types), serve it with the page, and:

```js
import { connect } from './embed.js'

const nosvibebot = connect() // sets --np-<token> custom properties on the page
nosvibebot.setTitle('2 characters') // next to the tool's name in the window
nosvibebot.setBadge(1) // next to it in the sidebar; null for none
nosvibebot.toast('Mira is low on HP', 'bad') // 'info' | 'good' | 'bad'
nosvibebot.navigate(['party']) // one of the window's pages, while this page is seen
nosvibebot.onVisibility((visible) => {}) // the page stays loaded while another is shown
nosvibebot.onTheme((theme) => {}) // theme.tokens: { accent: '#…', … }
```

`connect({ applyTheme: false })` leaves the page's styles alone. Outside NosVibeBOT (a
browser, or the tool's own window) `embedded` is false and every call does nothing, so the
same page works there.

It gives the page nothing of the game and no way to call NosVibeBOT. The page gets the game
from its own program, which talks to the tool API.

MIT.
