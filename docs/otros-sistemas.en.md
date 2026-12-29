# Windows, Linux and Intel Macs

[Español](otros-sistemas.md)

Undaload only comes out for Macs with Apple Silicon. The interface could already be drawn on other systems, because Rune runs on them; what's missing is everything around it.

| Part | Today, on macOS | What it would take |
|---|---|---|
| Locking up anything dangerous | `sandbox-exec` | AppContainer on Windows; bubblewrap or Landlock on Linux |
| Playing video | libmpv on `IOSurface` | Sharing the picture with Direct3D or DMA-BUF |
| TV | AirPlay and macOS's own playback | Another protocol that checks who it's talking to |
| Installing the programs you download | `.dmg`, `.pkg` and what macOS says about who signed them | Another way to tell who each one belongs to |
| Keys | Keychain | Windows Credential Manager; Secret Service on Linux |
| “Came from the Internet” mark | macOS quarantine | Zone.Identifier on Windows; Linux has none |
| Assistant | Metal | Vulkan or CUDA with llama.cpp |
| Antivirus, aMule, yt-dlp and FFmpeg | What each project publishes for macOS | Choosing and pinning the ones for each system |

**No sandbox, no release.** That's the condition for it to come out anywhere else.

**Intel Macs.** The code tells the architecture apart and has the packages pinned, but the assistant doesn't work on them and it hasn't been tested on any.

Want to start with one part? Tell us in an issue.
