# How to take part

[Español](CONTRIBUTING.md)

Thanks for looking. This is just what you need for your change to get in without going back and forth.

<h2 id="what-we-accept">What we accept</h2>

One person maintains this and answers for every line that reaches your Mac. So:

| What | How |
|---|---|
| A bug fix, with its test | Send it |
| A translation, checked by someone who speaks the language | Open an issue first |
| A feature, a screen or a big change | **Talk first.** Otherwise it's closed without review, even if it's well done |
| New or changed dependencies | **Talk first**, with why it's needed and its license |
| Publishing, signing, keys, updates or the filter for content involving minors | Not accepted unless you've talked to the maintainer first |

Nobody is given permission to merge or publish. A change that downloads or runs something while building or installing is closed. If you used an assistant to write it, you have to understand all of it and be able to explain it.

## Before you write code

- **A bug**: open an issue with the template. The steps to repeat it are half the work.
- **An idea**: tell us before you build it, especially if it adds a screen, a source or a dependency.
- **A security problem**: never in a public issue. See [SECURITY.md](SECURITY.md).

## Set up your Mac

```sh
rustup toolchain install 1.101.0 --component clippy --component rustfmt
cargo run -p undaload
```

While developing, the app only listens on this Mac and uses its own Trash, so it doesn't get in the way. The first build takes a while and needs about 20 GB.

## What a change needs

1. **`scripts/check.sh` passing.** It checks formatting, licenses, drawings, clippy warnings and tests. You need `node` and, for RAR files, the 7-Zip the app downloads when you open it once.
2. **A test for each new thing.** If it fixes a bug, one that failed before.
3. **Screenshots you've looked at**, if it touches the interface: light and dark, at 1120 and 390.
   ```sh
   scripts/capturas.sh /tmp/capturas resultados descargas
   ```
4. **Correct Spanish** in names, comments and texts: the code is written in Spanish. Comments only for what the code doesn't show.
5. **Everyday words** on screen: “412 people are sharing it”, not “412 seeders”. Every error says what happened and what to do.

How the parts fit together is in [the map of the code](../docs/arquitectura.en.md). The design is in [docs/diseno.md](../docs/diseno.md), in Spanish.

<h2 id="what-wont-get-in">What won't get in</h2>

- Turning off macOS checks, or asking people to.
- Getting around captchas, DRM, paywalls, limits or sign-ins.
- Sites dedicated to unauthorized copies.
- Usage statistics, ads or sending any data about the person using it.
- Letting the assistant run free commands, or decide alone what it asks about today.
- Anything that loosens the filter for sexual content involving minors.
- Dependencies with a license that `licencias/about.toml` doesn't allow.

## A new source

Each source is three pure functions (which addresses to ask, which path, and how to read the answer) in `crates/undaload-sources/src/adaptadores/`. The shared layer handles the network. It needs a sample answer in `tests/fixtures` **with no people's names, adult content or data of yours**, and a test with the normal, empty and broken answers.

## Commits and changes

- One change, one idea. Three small ones are better than one big one.
- The title says what changes for the person using it: “The date no longer covers the version count”.
- The person who sends it signs it and answers for it.
- Before you upload screenshots or network answers, check there's nothing of yours in them: names, folders, addresses or keys.

By sending a change you agree to publish it under the [project's license](../LICENSE).
