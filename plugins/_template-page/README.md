# Template: page

What a plugin with a page of its own starts from (`cargo xtask plugin new <id> --page`).
The page is under Plugins in the sidebar. Replace this with what your plugin does.

As it stands, the page lists the characters in the game, with their level and map, and keeps
the list up to date while it is open. That shows how a plugin tells its UI something
(`host.emit`) and does the work only while somebody looks (`host.listening`).
