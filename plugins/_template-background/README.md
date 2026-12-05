# Template: background

What a plugin that works in the background starts from
(`cargo xtask plugin new <id> --background`). It shows nothing but a settings panel, on the
Plugins page. Replace this with what your plugin does.

As it stands, it watches the HP of every character in the game and warns in NosVibeBOT's log
when it falls below a level set in its panel. That shows a loop for each character
(`attach`), settings for the whole plugin (`host.settings`), and a settings panel.
