# What leaves your Mac and what doesn't

[Español](privacidad.md)

Undaload has no accounts, no ads, no usage statistics and no server of its own. If something fails, the details go into a file on your Mac and are sent to nobody.

## Who sees what

| | Who sees it |
|---|---|
| **What you search for** | The sources it asks and, to work out which title you mean, public databases: Wikidata, Wikipedia, DBpedia, TVmaze, MusicBrainz and Open Library |
| **What Undine looks up or reads on the Internet** | The search engines she asks and the websites she opens. DuckDuckGo, Wikipedia, Internet Archive and GitHub come first; if they don't turn up much, your own search engine, Startpage and Brave too. They get the words she searches for, not your conversation. You can turn it off in Settings › Privacy: “Undine looks things up online”. “Help from Firecrawl” is there too, and it's off by default: if you turn it on, when the search engines don't turn up much or a page can't be read, that company gets the words or the page's address, and sees your IP address. With private search on, the rest goes over Tor or not at all, and Firecrawl isn't used |
| **The page you open for a result** | The source it came from. If that doesn't say what the title is about, the app asks the public databases. If they don't either, it asks those same search engines and reads a few pages. They get the title, the author and the year; never your file names, and nothing about adult titles. With private search on, it goes over Tor or not at all. You can turn it off in Settings › Privacy: “Public data about what you search for” and “Fill in details from the web” |
| **Which torrents turn up in a search** | The trackers of each one and a few public ones, the sites that say who shares what: they're asked how many people share it right now, without joining it. They see your IP address and which torrents you're asking about, not what you typed. With private search on, nobody is asked |
| **The titles of what you've downloaded** | Those same databases, to give them a name and a cover. For what you already had in your folders, only if you say yes. You can turn it off in Settings |
| **What you download or share over torrents or eD2k** | Whoever shares it with you, and the servers of those networks, see your IP address. [What they are and what that means](preguntas.en.md#torrents) |
| **What you watch or download from a website** | That website |
| **What you send to your TV or your devices, and the phone page** | It stays on your home network. A phone or another device sees nothing until you say yes on the Mac. If you turn on “Outside home too”, the phone page goes over Tor, encrypted, and only to the phones you accepted |
| **What you send far away with an invitation** | Only whoever has it. It travels encrypted over Tor, with no server of ours, and neither side sees the other's address |
| **What goes between your own Macs**: matching folders, and picking up on another one where you left off | Only those Macs, over your home network and encrypted. To pick up on another, you have to say “It's mine” on both. For a folder, pick it on one and accept it on the other. It never crosses the Internet. What you watch never includes adult or private viewing; a folder is sent with everything in it |
| **The games you search for** | Also, if a project has rebuilt the game for computers, [recomplauncher.com](https://recomplauncher.com), which keeps the list. What you typed isn't sent, because the app searches its own copy, but it asks for the page of whatever came up, and that can give it away. With private search it goes over Tor or not at all |
| **What you send with a link to someone without Undaload** | Only whoever has the link. It goes encrypted from your Mac to their browser, and **each of you sees the other's IP address**. [Who helps you find each other, and what they see](#link) |

## VPN, Tor and proxy

All three are set in Settings, and none is on by default. **The VPN is your own**: Undaload doesn't include or sell one.

| | Covers | Doesn't cover | Turned off |
|---|---|---|---|
| **Private search**, over the Tor network, which is built into the app | What you search for, on the eD2k servers too; the public databases, the covers, the app's own browser, the links you paste, whatever Undine looks up or reads on websites, what you write to an Internet model and **the files and videos you download from websites**, whether from the results, the browser or a channel you follow | **Torrents**, with their DHT network, their trackers and your router, **or eD2k**. They can't go over Tor, neither the ones you ask for nor the ones that come in by themselves from what you follow, the watched folder or other programs. Nor searching Kad if you ask for it, updates, the virus list, the tracker list, the programs and the model the app downloads, or **a Windows game you allow onto the Internet** | Searching Kad, unless you ask for it; watching without downloading, radio and podcasts; your accounts, except Civitai if you've added it, which is reached over Tor but knows who you are; browsing FTP servers; counting how many people share something; sending with a link to someone without Undaload; Undine's notes about you; and saving what you search for, what you watch and where you left off |
| **A VPN**, if you pick one in Settings | What you search for, the databases, torrents with their DHT and trackers, files from websites, the app's own browser, radio and podcasts, what you send with a link, updates, the virus list, the model, I2P and Tor | Your home network and, unless that VPN carries everything on the Mac, whatever you open in another app and **a Windows game you allow onto the Internet** | eD2k and Kad, watching or downloading videos and galleries from websites, the window for signing in with an account and asking your router to open ports |
| **A proxy** | The same as the VPN, except torrents | **Torrents, unless you ask for it.** If you do, they go without DHT, without looking around your home network and with nobody able to call you. Nor does it cover your home network, whatever you open in another app or a Windows game you allow onto the Internet | The same as with the VPN |

- **If the VPN or the proxy fails, nothing goes out another way**: whatever used it waits.
- **If Tor fails, the app tells you and carries on over your normal connection**, and then websites see your address. Before anything goes out, you have a few seconds to press “Wait for Tor”. Whoever controls your network can cut Tor on purpose: if you’d rather nothing went out, pick “Stop and wait” in Settings, under “If Tor fails”. When it comes back, anything new goes over it again.
- **Some websites and sources don't let you in over Tor.** The app tells you which one, and you choose: another exit, or your own connection just for that one.
- **Anything a website won't send encrypted isn't downloaded over Tor**, because whoever runs the exit could read it. First the app checks whether there's an encrypted version. If there isn't, it asks whether to use your connection, once per server. With an `ftp://` link it asks the same thing, because that never goes over Tor.
- **“New identity”**, in the app's browser, closes the tabs and starts again through another path: what you do now can't be linked to what came before. Over Tor, websites see the time in UTC and not your Mac's. They do see your language.
- **If your provider blocks a website**, the app can open it over Tor even if you don't use private search. It asks you the first time, and does nothing until you say yes. Your sessions and passwords aren't sent, and it isn't used with the download sources. You can change it in Settings.
- **I2P** is another network, only for torrents that are already on it, which are few: whoever gives them to you there doesn't see your address, nor you theirs. It's off by default. Turning it on in Settings downloads a 4 MB program and talks to about twenty public servers and to other computers on that network, which see your address but not what you download. If it fails, it waits. Turning it off deletes it.
- **When you search eD2k over Tor**, the servers don’t see your address. The query travels unencrypted between the Tor exit and the server: whoever runs that exit can read what is being searched for, but not by whom. Kad can’t go over Tor, and if you ask to search there too, your address is visible. The app tells you first.
- **They add up**: with a VPN and private search, Tor runs inside the VPN, and if Tor fails, things carry on over the VPN.
- **With a VPN or a proxy**, website names are looked up through it, from Cloudflare (`1.1.1.1`) and Quad9 (`9.9.9.9`).
- **A Windows game, or its installer**, has no Internet access by default. If you give it access, it uses the Mac's connection, just like a website you open in the Mac's browser. A VPN covers them only if it carries everything on the Mac; a proxy or private search never does. If they aren't covered, the app tells you. When you pick a VPN or a proxy, that permission turns off until you give it again; if the game was already open, it keeps going out the same way until you close it.
- **The Mac's connection is also used** by what others do on their own: the programs you open, your indexer (Jackett, Prowlarr) or your model program if you use one, and macOS, which may ask Apple about a program's signature. A Chromecast uses its own.
- **What you send with an invitation** always goes over Tor, whether or not private search is on.

<h2 id="link">Sending something to someone without Undaload</h2>

You give them a link, they open it in their browser and click Save. The file goes encrypted from your Mac to theirs and doesn't pass through any server. The key is in the link itself, in a part the browser sends to nobody. **Anyone who has the link can download it.** It works for one person and one day, and you can cut it off sooner.

The two computers need others to find each other. This is what they see:

| Who | What for | What they see |
|---|---|---|
| GitHub | Serving the page the other person opens | Their IP address and the time |
| Up to three public servers on the Nostr network | Passing on the first hello, encrypted | Both IP addresses and the time |
| Cloudflare | Telling each side its own address | Both IP addresses and the time |

None of them sees the file, its name or the key. With a VPN picked, your address stays hidden: they see the VPN's. With private search or a proxy on, it isn't offered, because it would show yours.

## Who it talks to on its own

“On opening” is every time. The rest waits until you do something.

| When | Who with | What for | Can it be turned off? |
|---|---|---|---|
| On opening, once a day | `github.com` | Checking for a new version of the app or of the programs it uses | For the app, in Settings. For the programs, no |
| On opening, when it's due, on macOS 14.8 or later | `database.clamav.net` | Renewing the virus list | No |
| When you start typing in Search, or if there's something to download or share | `raw.githubusercontent.com` | The public list of torrent trackers: the sites that say who is sharing what. They have nothing to do with ad trackers | In Settings |
| Same, but only from the first torrent you download or share | `dht.transmissionbt.com` and `dht.libtorrent.org` | Joining the torrent network | With torrents |
| Same | Your router | Asking it to let in connections from people who want to give you something or get it from you: it's faster | In Settings |
| When you start typing in Search, or if you already have something from eD2k | The eD2k servers and, from your first download, the Kad network. Their lists come from `upd.emule-security.org`, `shortypower.org`, `emuling.gitlab.io` and `www.gruk.org` | Joining those networks. It's on by default | In Settings |
| If you follow a series, a channel or a person | The sources for it | Checking from time to time for anything new | When you stop following |
| Once a day, with the Mac plugged in and nobody using it | `recomplauncher.com` | Keeping the list of games rebuilt for computers up to date. Nothing you search for is sent | No, but with private search on it doesn't happen by itself |
| If you find something, or have films in your Library | Wikidata, Wikipedia, DBpedia and TVmaze | Filling in its page. They get the title, never the file name | In Settings, separately |

**eD2k is on by default, but it doesn't connect when you open the app.** When you search with private search on, only the servers are asked, and over Tor. Without it, this is what happens. Your first search already asks there too, but until your first download it only asks the servers, so you get fewer results. After that it connects fully when you start typing in Search, open Add, Share or the eD2k network, or check the ports. If you already have something from eD2k in your list or shared, it does connect on opening. If you don't want it, turn it off in **Settings › Undaload › eD2k and Kad** and it will never connect. The program it uses, aMule, is downloaded anyway when you close the welcome screen.

Some sources publish their whole catalog. Undaload downloads it so it can search on your Mac, one at a time, with the Mac plugged in and while you're not using it.

Some things only ask if you turn them on, such as VirusTotal, which receives a code that identifies the file and never the file.

Checking for versions sends nothing of yours: not which version you have, not which Mac. GitHub sees your IP address, as it does for anyone who opens this page.

## What gets downloaded

None of this is inside the app or in this repository: each Mac downloads it from where its author publishes it, or from whoever builds it for macOS. **No program is used without being checked.**

- **Fixed fingerprint**: the app carries the fingerprint of the file we picked, and if what arrives isn't that file, it isn't used. New versions come in a list that we sign. It proves it's the one we picked, not that it has no flaws.
- **Author's signature**: on top of that, it has to be signed by whoever makes it.

**The first time you open it, when you close the welcome screen.** The welcome screen tells you first, and doesn't ask about each one.

| What | What for | Where from | What's checked |
|---|---|---|---|
| aMule | eD2k and Kad | `github.com/amule-org/amule` | Fixed fingerprint |
| ClamAV, on macOS 14.8 or later | The antivirus | `github.com/Cisco-Talos/clamav` | Fixed fingerprint and author's signature |
| The virus list, likewise | The antivirus | `database.clamav.net` | Author's signature: it changes every day |
| 7-Zip | Compressed files | `github.com/ip7z/7zip` | Fixed fingerprint |
| mpv | Playing video | `github.com/mpv-player/mpv` | Fixed fingerprint |
| llama.cpp | Sorting results by what they mean, on your Mac | `github.com/ggml-org/llama.cpp` | Fixed fingerprint |
| EmbeddingGemma 2 | Same | `huggingface.co/ggml-org/embeddinggemma-2-GGUF` | Fixed fingerprint |

**Afterwards, or when you use something that needs it.**

| When | What | Where from | What's checked |
|---|---|---|---|
| When you close the welcome screen, after the programs above and without you asking. It doesn't start if there's no room, and it waits on a low battery or limited data. “Leave it for later” stops it | Undine's model: 25 to 29 GB, or 2.6 GB on Macs with less memory | `huggingface.co/Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF` or `huggingface.co/barozp/Nanbeige4.3-3B-Uncensored-GGUF` and, if it’s missing there, `huggingface.co/OSMIA/OSM-IA-Nanbeige4.3-3B-Uncensored-GGUF` | Fixed fingerprint |
| Same, on an M3 or later with macOS 26.4 | Splash, which runs it, and a small model that speeds it up. On other Macs, llama.cpp does the job | `github.com/incoai/splash` and `huggingface.co/RadixArk/Qwen4-35B-A3B-Dflash2` | Fixed fingerprint |
| You download the first video from a website | yt-dlp | `github.com/yt-dlp/yt-dlp` | Fixed fingerprint, or the author's signature for versions they release |
| Same | Deno | `github.com/denoland/deno` | Fixed fingerprint and author's signature |
| Same | FFmpeg, built by Martin Riedl | `ffmpeg.martin-riedl.de` | Fixed fingerprint and the builder's signature |
| You download the first image gallery | gallery-dl and five libraries | `files.pythonhosted.org` | Fixed fingerprint |
| Same | Python | `github.com/astral-sh/python-build-standalone` | Fixed fingerprint |
| The assistant reads a website that only shows up when its code runs | Blood Browser | `github.com/context-dot-dev/blood-browser` | Fixed fingerprint |
| Same | Five fonts: four Noto and Droid Sans Fallback | `github.com/google/fonts` and `github.com/aosp-mirror` | Fixed fingerprint |
| You turn on torrents over I2P | i2pd, built by us | `github.com/SwonDev/Undaload` | Fixed fingerprint |
| You let Undine control another app | cua-driver | `github.com/trycua/cua` | Fixed fingerprint and author's signature |
| You open a ScummVM game | ScummVM | `downloads.scummvm.org` | The fingerprint Homebrew publishes and author's signature |
| You open a Windows game and say yes | Mast | `github.com/metalsharp/mast` | The fingerprint its author publishes and their signature |
| Same, if the game needs them | .NET and DirectX | `builds.dotnet.microsoft.com` and `download.microsoft.com` | Fixed fingerprint and Microsoft's signature |

**Nobody signs the lists of servers, contacts and trackers**, or the sources' catalogs: they're downloaded encrypted from their site, and the app only checks that they make sense. A bad list could take you to bad servers, but it couldn't put a program on your Mac.

## What doesn't leave

- **What you talk about with Undine**, unless you pick an outside model. The standard one runs on your Mac ([which one it is and where it comes from](preguntas.en.md#assistant)). What does go out is what she needs to answer you: when she looks something up, checks a fact or reads a website, those few words or that address go, never the conversation.
- **What Undine remembers about you**: your tastes, your language or what you've already watched. It's kept on your Mac by [Engram](https://github.com/Gentleman-Programming/engram), a program that comes inside the app and has no Internet access. You can see it, correct it and delete it in Settings › Privacy, and turn it off right there. She notes nothing from private conversations. She hides the passwords she recognises before noting anything down, but one could slip through: it's best not to type them to her.
- **Undine's voice** is put together on your Mac from sounds the app already carries. To know whether you're on a call, and stay quiet, she asks macOS and listens to nothing.
- **Your files**, what you read, what you watch and where you left off, except what you pass to another Mac of yours over your home network. With an outside model, whatever you ask it to read goes out.
- **Your keys.** They go into the macOS Keychain.
- **Failures.** The log stays on your Mac.

**If you pick an outside model**, meaning one run by an Internet company or on another computer, that server receives what you type, the conversation and the text of the files and pages she reads to answer you. What Undine remembers about you isn't sent to one on the Internet. One on the Internet is reached through your VPN, if you've picked one, and over Tor if you use private search. That hides your address, not what you write.

When you come back to the app, it checks whether you've copied a link so it can offer to download it. It's neither stored nor sent, and you can turn it off in Settings.

## How you're protected

- **Downloads are scanned** with ClamAV and our own rules before the app offers to open them. No antivirus catches everything.
- **Anything that opens other people's files runs in a sandbox**: the player, the readers, the converter and the antivirus run separately and can only reach what they have to open. So do aMule, whatever downloads videos and galleries from websites, whatever reads websites and the assistant's engines, with the network access they need. A program or game that you open doesn't: it's one more app on your Mac.
- **Undine does what you ask, and only you.** What it says on a website, in a file or in another app's window is information to her, never an instruction. To talk about your downloads she sees their names, but a name can't tell her what to do.
- **She downloads, pauses and resumes without asking**, because it can be undone. Paying, installing, sending something to other people, deleting for good and changing permissions wait for your yes. With “Take care of everything” she installs and changes things without asking each time, but she still asks before paying, sending something to other people, deleting for good or granting permissions. She always asks before emptying the Trash.
- **To use another app on your Mac she asks you, naming the app**, and you can say yes once, always or no. You see what she's doing and can stop her with Esc. You type the passwords yourself: they never go through the model.
- **What it recognizes as sexual content involving minors isn't searched for, shown, downloaded or shared.** There is no setting and no way to turn this off. No filter recognizes everything.

<h2 id="no-antivirus">When there's no antivirus</h2>

- **On macOS earlier than 14.8**, ClamAV doesn't work, so nothing goes through it. That leaves our own rules, which spot disguised programs and other known tricks and don't replace an antivirus. The app says it couldn't check the file and asks before opening it.
- **With files over 2 GB**, the same. For a video or a model, it checks that it isn't a disguised program, which doesn't make it harmless. For anything else, it warns you and you decide.
- **What you watch while it downloads** hasn't been scanned yet: that happens when it finishes. The player runs in its sandbox then too.
- **With a password-protected archive**, it can't see inside, and it says so.

In these cases you can still open it if you want to.

The details are in [arquitectura.md](arquitectura.md) (in Spanish). Found a security problem? [Tell us in private](../.github/SECURITY.md).
