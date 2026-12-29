# A map of the code

[Español, y mucho más largo](arquitectura.md)

Undaload is a native macOS app for Apple Silicon, written in Rust on top of [Rune](https://github.com/anomalyco/rune). This page tells you where to look. The full document, with the reasoning behind each part, is only in Spanish, and so are the names in the code.

## Where things live

| You want to change | Go to |
|---|---|
| A screen, a component, Undine or the design system | [`undaload-ui`](../crates/undaload-ui) |
| A source, the ranking or how duplicates are merged | [`undaload-sources`](../crates/undaload-sources) |
| Downloads, malware scanning, ports or the database | [`undaload-engines`](../crates/undaload-engines) |
| The assistant: her model, what she decides and what she can do | [`undaload-brain`](../crates/undaload-brain) |
| The video player | [`undaload-reproductor`](../crates/undaload-reproductor) |
| The readers for comics, PDFs, books and audio | [`undaload-taller`](../crates/undaload-taller), with the text formats in [`undaload-lectura`](../crates/undaload-lectura) |
| The dotted covers | [`undaload-estampas`](../crates/undaload-estampas) |
| Sending things: at home, in [`undaload-casa`](../crates/undaload-casa); far away, over Tor | [`undaload-compartir`](../crates/undaload-compartir) |
| The built-in browser | [`undaload-navega`](../crates/undaload-navega) |
| How the app updates itself, and how it undoes a bad update | [`undaload-actualizar`](../crates/undaload-actualizar) |
| Which version of each helper program is used | [`undaload-piezas`](../crates/undaload-piezas) |
| Translations | [`undaload-idioma`](../crates/undaload-idioma) |
| Shortcuts, the widget, Safari: whatever macOS only allows in Swift | [`macos/`](../macos) |

## Four rules that explain most of it

1. **The interface is a function of the state.** Anything that happens off its thread comes back as an event and is applied in order, in `runtime::poll`.
2. **Files from strangers are opened in a box.** The player, the readers and the antivirus are separate processes, sandboxed, and can only reach what they were asked to open.
3. **A source is three pure functions:** which addresses to ask, which path, and how to read the answer. A shared layer does the networking, the retries and the limits. That’s why each one can be tested with a saved answer and no internet.
4. **The assistant only has the tools the app gives her.** The app runs them, and it decides what needs a yes first. [Why](decisiones/002-el-asistente-usa-el-mac.en.md).

## Build and check

You need [rustup](https://rustup.rs), which picks up the right toolchain from `rust-toolchain.toml`, and Apple’s command line tools (`xcode-select --install`). The full Xcode is only needed to package the app.

```sh
cargo run -p undaload     # the app
scripts/check.sh          # formatting, licenses, lints and tests; needs node
```

Before you start on something big, read [how to take part](../.github/CONTRIBUTING.en.md).
