<p align="center">
  <img src="packaging/macos/AppIcon.png" alt="Muxy" width="128" height="128">
</p>

<h1 align="center">Muxy</h1>

<p align="center">Lightweight and Memory efficient terminal multiplexer built with Rust, GPUI and libghostty.</p>
<p align="center"><a href="#install">Mac</a> | <a href="docs/user-guide/getting-started.md#windows-desktop-app">Windows</a> | <a href="docs/user-guide/getting-started.md#linux-desktop-app">Linux</a> | <a href="https://apps.apple.com/de/app/muxy/id6762464046?l=en-GB">iOS</a> | <a href="https://play.google.com/store/apps/details?id=com.muxy.app">Android</a> | <a href="https://discord.gg/4eMXAmJQ2n">Discord</a></p>

## Screenshots

<img height="1592" alt="image" src="https://github.com/user-attachments/assets/eca8fb92-b2f4-4a53-a25f-6f75316222af" />

## Top level features

- Background sessions
- Remote sessions
- Split panes
- Git worktrees
- Extensions
- Mobile companion apps (iOS & Android)
- AI coding agent integrations
- 41 themes tuned for readable contrast
- TUI

## Install

The desktop app runs on macOS 14 or newer, on Apple Silicon or Intel.

```bash
brew install --cask muxy-app/tap/muxy
```

Or download the DMG for your Mac from the [latest release](https://github.com/muxy-app/muxy/releases/latest).

On **Windows 11**, download the portable ZIP for x64 or ARM64, extract it and
run `muxy-app.exe`. See the [Windows guide](docs/user-guide/getting-started.md#windows-desktop-app)
for stable and beta downloads, checksums and manual updates.

On **Ubuntu 24.04**, use the [quick installer](docs/user-guide/getting-started.md#quick-installer-with-in-app-updates)
for the latest stable release and in-app updates, or download a **`.deb`** or
**AppImage** from the [latest release](https://github.com/muxy-app/muxy/releases/latest).
The [Linux section](docs/user-guide/getting-started.md#linux-desktop-app) covers all
three formats. See [Beta builds](docs/user-guide/getting-started.md#beta) for beta
installs. Linux support is experimental, targeting x86_64 and ARM64.

The `muxy` CLI and server also run on their own, on macOS and Linux:

```bash
brew install muxy-app/tap/muxy-cli
```

See [Getting started](docs/user-guide/getting-started.md) for the install script, upgrading from 1.x, and beta builds.

## Documentation

See [docs](https://muxy.app/docs).

## License

[Apache 2.0](LICENSE). Code contributed before the switch from MIT remains under the MIT License; see [NOTICE](NOTICE).
