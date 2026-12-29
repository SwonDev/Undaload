# Install Undaload

[Español](instalar.md)

You need a Mac with Apple Silicon (M1 or later) and macOS 13 or later. Some things need more: [what each part needs](#what-each-part-needs).

1. **Download** `Undaload.dmg` from the [latest version](https://github.com/SwonDev/Undaload/releases/latest), open it and drag Undaload to Applications.
2. **Open it.** macOS will say that Apple cannot check it for malicious software. Click **Done**. Not the blue button: that one is “Move to Trash”.
3. **Allow it.** In **System Settings › Privacy & Security**, scroll down to Security and click **Open Anyway**. The button stays there for about an hour after you try to open the app. macOS asks again: click **Open Anyway** once more, not the blue button or “Done”, which leave it unopened. Then it asks for your Mac password.

<picture><source media="(prefers-color-scheme: dark)" srcset="media/instalar-aceptar-oscuro-en.webp"><img alt="Step 2. The macOS warning says “Undaload” was not opened. Of the two buttons, not Move to Trash: click Done" src="media/instalar-aceptar-claro-en.webp" width="418" align="top"></picture><picture><source media="(prefers-color-scheme: dark)" srcset="media/instalar-abrir-oscuro-en.webp"><img alt="Step 3. In Privacy &amp; Security, under Security, it says “Undaload” was blocked. The button is Open Anyway" src="media/instalar-abrir-claro-en.webp" width="418" align="top"></picture>

The drawings show macOS 27, but not that second question; the steps are the same on macOS 15 and 26. On macOS 13 and 14, Control-click the app, choose **Open**, then click **Open** again.

What you download is saved in `Downloads/Undaload`. With your first torrent, macOS will ask for permission for the local network, and Undaload tells you what it's for just before. It will also ask about notifications and, if you use eD2k, about **“amuled”**: that's the program Undaload uses for eD2k, and without that permission it's slower.

You only do this once. Later versions [are installed by the app itself](actualizar-y-quitar.en.md).

## Why macOS warns you

Apple checks apps from developers who pay for its Developer Program, and this project doesn't. The warning means that **Apple hasn't looked at it**. It doesn't mean something bad was found, or that Apple vouches for it: that call is yours, which is why all the code is here.

You do not need to turn off any protection on your Mac or paste commands into Terminal. If a guide asks you to, it is not ours. This repository is the only place to download it from.

Apple explains it on [its own page](https://support.apple.com/en-us/102445). On a Mac managed by a company or a school, the button may have been removed.

## Check what you downloaded

Each version comes with the fingerprint of its files in `SHA256SUMS`. With both files in Downloads:

```sh
cd ~/Downloads && shasum -a 256 -c SHA256SUMS --ignore-missing
```

It should say `Undaload.dmg: OK`. That proves the download wasn't damaged, or changed by someone along the way. It proves nothing else: the fingerprint is on the same page as the file. To know that we signed the app, [check its signature](../.github/SECURITY.md#public-keys).

## If something goes wrong

| What you see | What to do |
|---|---|
| “Is damaged and can’t be opened” | The download got damaged. Delete it, download it again from here and check the fingerprint |
| There is no “Open Anyway” | Try to open Undaload and look again right away: the button appears after the attempt |
| “It has to be in Applications to update” | You opened it from the `.dmg`. Drag it to Applications and open it from there |

## What each part needs

| To | Chip | macOS | If you don't have it |
|---|---|---|---|
| Search, download, share and read | M1 or later | 13 | It won't open |
| Play videos inside the app | M1 or later | 14 | They open in another app |
| Use the antivirus | M1 or later | 14.8 | [What happens without it](privacidad.en.md#no-antivirus) |
| Talk to Undine | M1 or later | 13.3 | Everything else works the same |

<h2 id="undine">Which model Undine uses on your Mac</h2>

| Your Mac | Undine uses | Download |
|---|---|---|
| 8 GB of memory | The small model | 2.6 GB |
| 16 GB, with an M1 or M2 | The small model or, if the app measures that your Mac can handle it, the light version of the large one | 2.6 or 25 GB |
| 16 or 18 GB, with an M3 or later and macOS 26.4 | The large one, in its light version | About 26 GB |
| 24 GB or more | The large one | 25 to 29 GB |

The app looks at your Mac, picks one and downloads it by itself when you close the welcome screen. “Leave it for later” stops it. When it's done, it tests it, and if it's slow or doesn't fit, it settles for a lighter one. With 16 or 18 GB and a macOS older than 26.4 you get the small one, and updating macOS is enough to get the large one.

The small one understands less and gets more things wrong. We measured it on a 24 GB Mac limited to the memory of an 8 GB one, not on a real 8 GB Mac. If you have another computer at home with more memory, you can use its model from Settings. [What they are](preguntas.en.md#assistant).

## Compatibility

- **macOS 13 works, but Apple no longer fixes it.** Its last security patch is from August 2025. We recommend one that still gets them: today, macOS 14.8 or later, which is also what the antivirus needs.
- **In macOS 27.3 one permission changes its name**, the one the assistant needs to control other apps: it's now “System & App Protection Override”. Undaload is ready for the change and tells you what it's called on your Mac, but **we haven't tested it on 27.3**: the latest we've tested is 27.2.1. Nothing else uses that permission. If something doesn't work, [tell us](preguntas.en.md#report-a-bug).

## How much space it takes

- **The first time**, it downloads about 750 MB of helper programs, which take up 950 MB: eD2k, the antivirus, the video player and the part that sorts by meaning. The welcome screen tells you before it starts.
- **Undine's model is separate**: 25 to 29 GB, or 2.6 GB on Macs with less memory, and it needs another 10 GB free. It downloads by itself after all of the above; if you don't want it, click “Leave it for later”. [Which one your Mac gets](#undine).
- **A few more, only if you use them**, such as what it takes to download videos from websites. [The full list, with addresses](privacidad.en.md#what-gets-downloaded).
