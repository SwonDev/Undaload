# 003. MIT for Undaload's code

[Español](003-licencia.md)

*This explains a decision. It isn't legal advice.*

Accepted in December 2026.

**The problem.** Choosing a license for our own work that doesn't clash with other people's, so that anyone looking can tell whose is whose.

**What was decided.** Undaload's code is under [MIT](../../LICENSE): you can use it, change it, sell it and put it in another program, closed ones included, on one condition: keep the notice.

## Whose is whose

| What | Where it is | License |
|---|---|---|
| Undaload: the code, the icons and the texts | In this repository | MIT |
| rqbit, in BoltTorrent's variant | Copied in `vendor/`, with our changes marked | Apache-2.0. It keeps its own license and notices |
| The other libraries | Inside the app once it's built | MIT, Apache-2.0, BSD and others that allow the same. Two are MPL-2.0 and are used unmodified |
| The Inter, IBM Plex Mono, OpenDyslexic and Fredoka typefaces | Inside the app | OFL: they come with a program and aren't sold on their own |
| aMule, ClamAV, FFmpeg, yt-dlp, mpv, gallery-dl, ScummVM and Mast | **Neither in the repository nor in the app.** Each Mac downloads them from their official site | Almost all GPL or AGPL. The full list is in [licencias.md](../licencias.md) |

Nothing that goes inside is GPL, and `scripts/licencias.py` stops any change that would bring it in.

## And mpv, which is GPL and loads inside

mpv is the delicate one. It isn't distributed with Undaload, but the player loads it into its own process once downloaded, and the build that's downloaded is under GPL-3.0 or later.

The GPL sets conditions **on distributing**, not on using. Whoever uses Undaload puts the two together on their own Mac, for themselves, and the GPL allows that without asking for anything. We only distribute our own part: mpv isn't in the app, in the `.dmg` or in this repository.

**MIT code can go into a GPL work, but not the other way around.** If someone distributes the two together, for example an app with mpv already inside, the whole thing has to be under the GPL: delivered under that license, with the source of everything on offer, and never closed. Since there are Apache-2.0 libraries inside, it would have to be version 3. Our code allows that. Another way out is to build mpv without its GPL parts (`-Dgpl=false`), which makes it LGPL.

The others are simpler: they're separate programs. They can sit side by side, each under its own license and with its source available to whoever receives it.

## What was turned down

| Option | Why not |
|---|---|
| Apache-2.0 | Very similar, with more text. It adds a patent clause that isn't needed here |
| GPL-3.0 | It would force other people's versions to be open. We'd rather anyone could use the code |

**What it costs.** Someone can close a copy, including the part that scans and sandboxes downloads. Ours will stay open.
