# 004. The app is signed with nobody's personal details

[Español](004-firma.md)

Accepted in December 2026.

**The problem.** macOS wants every app to be signed, and a signature can say who made it.

| Option | What you see when you open it | Against |
|---|---|---|
| Distribution certificate and Apple's review | Opens with no warnings | Needs a paid account the project doesn't have |
| Development certificate from a normal account | “Open Anyway” | **It carries its owner's name, email and identifier**, and anyone can read them with one command |
| Local signature, no certificate | “Open Anyway” | Saved keys and permissions may be asked for again with every version |
| **Our own certificate, called “Undaload”** | “Open Anyway” | It has to be kept safe, along with a spare: if both are lost, installed copies stop updating and the app has to be downloaded by hand |

**What was decided.** Never with anyone's personal details. It's signed with our own certificate (`scripts/crear-firma.sh`), which says nothing about anyone and lets macOS recognize every version as the same app. `scripts/disco.sh` rejects any other.

Each version is also signed with a key of the project's, and the app doesn't install any version without it. [The public keys and how to check the signature](../../.github/SECURITY.md#public-keys). The two private keys are kept out of GitHub, so each version is prepared on a Mac with `scripts/publicar.sh` and uploaded by a person with `scripts/subir.sh`.

**What it costs.** It doesn't get rid of the macOS warning, which shows up the first time. What the app installs by itself no longer has it. It's explained in [instalar.en.md](../instalar.en.md).

If there's ever a distribution account, `rune bundle --notarize` already knows how to use it.
