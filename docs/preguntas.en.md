# Questions

[Español](preguntas.md)

- [macOS says it cannot check it, or that it is damaged. Is it a virus?](#macos-warns)
- [Where do the results come from? Do I have to set anything up?](#sources)
- [What are torrents and eD2k? What does it mean that people see my IP?](#torrents)
- [What leaves my Mac? What about my chats with the assistant?](#what-leaves)
- [Does it run on my Mac? On Windows, Linux or a phone?](#where-it-runs)
- [How much space and memory does it use without the assistant?](#how-much-it-uses)
- [Who is Undine? Which model does she use and what does she need?](#assistant)
- [Does it open games? What if something couldn't be scanned?](#opening)
- [How safe is it to send something to someone or use the phone page?](#sharing)
- [It does not download, or fails with a VPN or at work](#no-download)
- [After updating it closed, or my settings are gone](#after-updating)
- [How do I report a bug without showing my own things?](#report-a-bug)
- [I posted something private in an issue](#private)
- [Why was my issue closed? When will it be fixed?](#closed)
- [Can you add this site?](#add-a-site)
- [Can I translate it or help?](#help)
- [I hold rights over something shown here, or I want something removed](#rights)

<h2 id="macos-warns">macOS says it cannot check it, or that it is damaged. Is it a virus?</h2>

“Cannot check” means that Apple has not looked at it, because that costs money and this project does not pay for it. It doesn't mean something bad was found, or that Apple vouches for it. [How to allow it, and only it, and how to check your download](instalar.en.md).

If it says it is **damaged**, the download got damaged: delete it and get it again from this repository. Do not turn off any protection on your Mac.

<h2 id="sources">Where do the results come from? Do I have to set anything up?</h2>

There's nothing to set up: it comes with dozens of sources ready to use, such as Internet Archive, Project Gutenberg, Wikimedia Commons, LibriVox, Hugging Face and Homebrew. In **Sources** you can see which ones they are and what each one answered. Without installing it, [they're in the code](../crates/undaload-sources/src/adaptadores), one per file. You can add others: a website, an RSS channel or an indexer such as Jackett or Prowlarr. Undaload has no catalog of its own and hosts nothing: it asks other people's sites.

<h2 id="torrents">What are torrents and eD2k? What does it mean that people see my IP?</h2>

They're networks where people pass files to each other, with no website in between. While you download something you also give pieces of it to others, and everyone involved sees your IP address, which reveals your Internet provider and roughly where you live.

Torrents and eD2k can each be turned off in Settings, and downloads from a website don't use them.

<h2 id="what-leaves">What leaves my Mac? What about my chats with the assistant?</h2>

What you talk about with Undine doesn't leave, unless you pick an outside model: the standard one runs on your Mac and there's no service behind it. Neither does what she remembers about you. Searches, yours or hers, reach the sources, some public databases, such as Wikidata, and the search engines she uses. On torrents and eD2k your IP address is visible. [The full list, with who and why](privacidad.en.md).

<h2 id="where-it-runs">Does it run on my Mac? On Windows, Linux or a phone?</h2>

Only on Macs with Apple Silicon (M1 or later) and macOS 13 or later, and some things need more: [see the table](instalar.en.md#what-each-part-needs). It doesn't run on Intel Macs. There's no version for Windows, Linux, iPhone or Android, and no date for one; [this is what's missing](otros-sistemas.en.md).

From your phone, on your home Wi-Fi, you can open the page the app itself serves: **Share › From your phone** shows a code to scan. In the same place you can turn on “Outside home too”, which goes over Tor and needs a Tor browser on the phone. To send it links there's an extension for Safari, Firefox, Chrome and similar browsers, in Settings.

<h2 id="how-much-it-uses">How much space and memory does it use without the assistant?</h2>

On disk, 325 MB for the app and 950 MB for the programs it downloads the first time.

As for memory, the app uses about 170 MB idle when newly installed on an 8 GB Mac, and about 400 on a 24 GB one after months of use. It goes up when it's busy: we've seen close to 600 there. The rest are separate programs, and they only add to it while they work:

- **The antivirus**, between 1.3 and 1.7 GB while it checks a file. If the Mac is short of memory, it closes as soon as it's done.
- **The part that sorts results**, about 230 MB. It closes after five minutes without use.
- **eD2k**, about 50 MB idle. You can turn it off in Settings.

<h2 id="assistant">Who is Undine? Which model does she use and what does she need?</h2>

Undine is the assistant: talk to her in your own words, and she searches, downloads and runs Undaload for you. She can also search the Internet and, if you let her, use other apps on your Mac. She's optional.

**The app picks the model that runs best on your Mac.** [Which one you get and how much space it takes](instalar.en.md#undine). Both run on your Mac, and their fingerprint is checked when they're downloaded:

- **The large one is Qwen4 35B A3B**, in an uncensored version by [Abiray on Hugging Face](https://huggingface.co/Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF), under the Apache 2.0 license.
- **The small one, for Macs with less memory, is Nanbeige4.3 3B**, in an uncensored version by [barozp on Hugging Face](https://huggingface.co/barozp/Nanbeige4.3-3B-Uncensored-GGUF), under the Apache 2.0 license. If it’s missing there, the same file comes from [OSMIA](https://huggingface.co/OSMIA/OSM-IA-Nanbeige4.3-3B-Uncensored-GGUF). It understands less and gets more things wrong.

If another program on your Mac is already running a model that's just as good, the app uses that one and doesn't download its own.

**“Uncensored”** means it doesn't refuse to talk about a topic. It can also be wrong, make things up or say something offensive. **The limits aren't set by the model but by the app**: the app is what does things, asks for permission and runs the filter for sexual content involving minors.

**She downloads, pauses and resumes without asking**, and it can be undone. Paying, installing, sending something to other people or deleting for good waits for your yes. With “Take care of everything” she installs and changes things without asking each time, but she still asks before paying, sending something to other people, deleting for good or granting permissions. She always asks before emptying the Trash.

**She remembers you, only on your Mac**: your tastes, your language or what you've already watched. In **Settings › Privacy** you can see it, correct it, delete it or turn it off.

**She speaks and makes sounds.** You can turn them down or off in Settings, and she goes quiet on her own when something is playing or you're on a call. Her voice and the sounds have [their own license](../crates/undaload-voz/audios/LICENSE).

**An outside model** is one on another computer or run by an Internet company. Undaload doesn't include any: if you set one up in Settings, [it receives what you type and whatever Undine reads to answer you](privacidad.en.md#what-doesnt-leave).

<h2 id="opening">Does it open games? What if something couldn't be scanned?</h2>

It organizes them, and opens them if you click. ScummVM and Windows games need a separate program: the first is downloaded when you open one, and for the second it asks you before. A game is one more program: once open, it can do what any other can.

If the antivirus couldn't handle something, the app says so and asks before opening it. That happens on macOS earlier than 14.8, with files over 2 GB and with password-protected archives. For a large video, it only checks that it isn't a disguised program. [What gets checked in each case](privacidad.en.md#no-antivirus).

<h2 id="sharing">How safe is it to send something to someone or use the phone page?</h2>

**An invitation** travels encrypted from your Mac to theirs over the Tor network, without going through any server of ours, and neither of you sees the other's IP address. Anyone who has the invitation to a folder can get in, whoever they are. A single-use one belongs to the first person who starts downloading. Sharing a folder “with anyone” is different: it goes over torrents, and the app warns you first.

**A link**, for someone without Undaload, opens in any browser. The file goes encrypted from your Mac to theirs, without passing through any server, but **you both see each other's IP address**. It works for one person and one day, and your Mac has to be on. On some company networks it won't connect, and it says so before it starts. [Who helps you find each other, and what they see](privacidad.en.md#link).

**The phone page** opens from your home network, and it's encrypted. If you turn on “Outside home too”, you can also get in over Tor, without opening any port. A new phone sees nothing until you say yes on the Mac, after checking that both show the same digits.

<h2 id="no-download">It does not download, or fails with a VPN or at work</h2>

1. Read the row: almost always nobody is sharing it right now, and it says so.
2. If it happens with everything, open **Connection**, at the bottom left. It tells you the cause.
3. **With a VPN picked in Settings**, everything stops if it drops, and nothing goes out any other way, except on your home network. eD2k is off, and videos and galleries from websites aren't downloaded. The VPN is your own: [Undaload doesn't include one](privacidad.en.md#vpn-tor-and-proxy).
4. **On a company or school network** these networks may be closed, or certificates replaced. If it works at home, that is why, and the app does not get around it.

Still stuck? [Report it](#report-a-bug). Don't post passwords, including the ones for your VPN or your proxy, which is the server some networks make you go through.

<h2 id="after-updating">After updating it closed, or my settings are gone</h2>

If a new version won't open, the previous one comes back with your data. If it opens and fails later, the old one doesn't come back by itself: [download the earlier one](actualizar-y-quitar.en.md). **Do not delete** `~/Library/Application Support/Undaload`: that is where it lives. Quit the app, open it again and, if it is still wrong, report it with the version you had and the one you have now.

<h2 id="report-a-bug">How do I report a bug without showing my own things?</h2>

With the [form](https://github.com/SwonDev/Undaload/issues/new?template=1-fallo.yml). It needs the version, macOS, the chip and the steps. The app never sends a report by itself.

If you are asked for the log, it is at `~/Library/Application Support/Undaload/diario.txt`. The app hides addresses, paths and anything in quotes as it writes it. **Even so, open it with TextEdit, read all of it and copy only the lines from when it failed.** Before sending anything, check that it does not include:

- your name, your Mac’s name or your folders’ names;
- what you were searching for or downloading;
- IP addresses, passwords, tokens or cookies.

The reports macOS makes (`.ips`) carry your user name and more: paste only the beginning and the part that names Undaload. Never send a `.db` file or the whole folder.

<h2 id="private">I posted something private in an issue</h2>

1. **If it was a password, a token or a cookie, change it now**: assume someone has read it.
2. Delete the comment or remove the attachment. Editing is not enough: GitHub keeps the earlier text, and under “edited” you can delete that revision.
3. If you can't delete it, tell us and we'll delete it from here. Hiding it on GitHub only collapses it, and anyone can expand it.

<h2 id="closed">Why was my issue closed? When will it be fixed?</h2>

**As a duplicate**: it is closed with a link to the other one, and continues there. If you think it is not the same, say so and it is reopened. **For missing details**: it is closed if nobody answers what was asked, and reopened as soon as they are there. None is closed automatically for being old.

One person runs this in their free time. There are no deadlines, so none are promised. A 👍 on the issue helps more than another comment.

<h2 id="add-a-site">Can you add this site?</h2>

Suggest it with the [form](https://github.com/SwonDev/Undaload/issues/new?template=3-fuente.yml). Sites with DRM, paid ones or those that need a subscription are **not** added, even if you have one: it would mean breaking their protection, and Undaload does not do that. The rest [is in the contributing guide](../.github/CONTRIBUTING.en.md#what-wont-get-in).

<h2 id="help">Can I translate it or help?</h2>

Yes. The texts are in `crates/undaload-idioma/textos`, one `.po` per language. Open an issue first so it is not done twice, and have it checked by someone who speaks the language. [Which changes are accepted](../.github/CONTRIBUTING.en.md#what-we-accept).

<h2 id="rights">I hold rights over something shown here, or I want something removed</h2>

Use the [takedown form](https://github.com/SwonDev/Undaload/issues/new?template=4-retirada.yml). If you would rather not do it in public, [write in private](https://github.com/SwonDev/Undaload/security/advisories/new). Say what it is, where it is and what your relation to it is.

- **An image, a text or code.** If something in the repository is yours and should not be there, tell us and we will remove it. What the images show is in the public domain or openly licensed, and [credited](media/creditos.md).
- **Your website.** If you do not want Undaload to search it, write to us: we will look into it and answer you.
- **A work that is on another website.** Undaload neither stores nor serves anyone’s works, so there is nothing to delete here: the site that has it is the one to ask.

You can also use [GitHub’s form](https://github.com/contact/dmca).
