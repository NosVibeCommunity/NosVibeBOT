// What the window of NosVibeBOT looks like, for it and for the UI of every plugin:
//
// * tokens.css: the colours, sizes and fonts, as CSS variables;
// * base.css: how the plain parts look (buttons, fields, chips, notices);
// * the components of this file, which are those parts.
//
// The window loads both stylesheets once (apps/nosvibebot/src/styles.css); a plugin never
// imports them.

export { Icon, type IconName } from './Icon.tsx'
export { Button, Chip, Divider, Empty, Field, IconButton, Notice, Search, Segmented, Select, Switch, Toolbar } from './components.tsx'
