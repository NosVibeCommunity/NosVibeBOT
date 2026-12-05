# Security

NosVibeBOT runs as administrator on its players' PCs. A hole in it is a hole in their
machines, so reports are welcome and are handled first.

## Reporting

**Do not open a public issue.** Use GitHub's private reporting instead: the **Security**
tab of this repository → **Report a vulnerability**. Say what you found, how to see it
happen, and what somebody could do with it. You get an answer within a week.

Please give us the time to fix it before you tell others. You are named in the fix and
the changelog unless you would rather not be.

## What counts

[docs/SECURITY_MODEL.md](docs/SECURITY_MODEL.md) says what NosVibeBOT promises. Anything
that breaks a promise made there is a vulnerability, for instance:

- a tool, a web page or another machine doing something the player did not allow it;
- a tool, a macro, a config or a set reaching a file, a process or anything else outside
  the game;
- a macro leaving its sandbox;
- something other than NosVibeBOT's own page calling the commands of the window;
- a program that is not elevated getting NosVibeBOT to do for it what needs elevation.

What does not count, because NosVibeBOT does not claim otherwise:

- a plugin doing harm once it is merged (plugins are trusted code; the hole would be in
  the review);
- a layout file the player installed doing harm inside the game;
- malware that already runs as the player using a token or a file of the player's;
- the game or its publisher noticing NosVibeBOT;
- anything in how the game itself works.

## Versions

Only the latest version is fixed. There are no releases yet: until there are, that is the
`main` branch.
