<p align="center">
  <img src="packaging/macos/AppIcon.png" alt="Muxy" width="128" height="128">
</p>

<h1 align="center">Muxy</h1>

<p align="center">A lightweight, memory-efficient terminal multiplexer built with Rust, GPUI and libghostty.</p>
<p align="center"><a href="docs/user-guide/getting-started.md#macos-desktop-app">Mac</a> | <a href="docs/user-guide/getting-started.md#windows-desktop-app">Windows</a> | <a href="docs/user-guide/getting-started.md#linux-desktop-app">Linux</a> | <a href="https://apps.apple.com/app/muxy/id6762464046">iOS</a> | <a href="https://play.google.com/store/apps/details?id=com.muxy.app">Android</a> | <a href="https://discord.gg/4eMXAmJQ2n">Discord</a></p>

## Screenshot

<img height="1592" alt="The Muxy desktop app with projects, a terminal and source control" src="https://github.com/user-attachments/assets/eca8fb92-b2f4-4a53-a25f-6f75316222af" />

## Features

Terminals run in a background server, so they keep running when you quit the
app, and the desktop app, terminal UI and phone apps can show the same terminal.

- **[Terminals](docs/features/terminal.md):** tabs, split and floating panes, and a drop-down Quick Terminal
- **[Projects](docs/features/projects.md):** workspaces, Git worktrees and [layouts](docs/layouts/overview.md) you can check in
- **[AI agents](docs/features/ai-agents.md):** see which agents are working, waiting for you or done, with no setup
- **[Composer](docs/features/composer.md):** write long prompts with files and images
- **[Git](docs/features/git.md):** review changes, commit, push and open pull requests
- **[Browser](docs/features/browser.md):** open web pages in tabs and splits, and control them from the CLI
- **[Remote servers](docs/features/remote-servers.md):** work on other computers over SSH or by pairing
- **[Mobile apps](docs/features/mobile.md):** use your terminals from iOS and Android, with push notifications
- **[Terminal UI](docs/features/terminal-ui.md) and [CLI](docs/features/muxy-cli.md):** use Muxy from any terminal, or script it
- **[Extensions](docs/extensions/overview.md):** add tabs, panels, commands and more with web tooling
- **[Themes](docs/user-guide/settings.md#themes):** 82 themes tuned for readable contrast

## Install

| Platform | Requires | Install |
| --- | --- | --- |
| [macOS](docs/user-guide/getting-started.md#macos-desktop-app) | macOS 14 or newer, Apple Silicon or Intel | Homebrew or DMG |
| [Windows](docs/user-guide/getting-started.md#windows-desktop-app) | Windows 11, x64 or ARM64 | Portable ZIP |
| [Linux](docs/user-guide/getting-started.md#linux-desktop-app) (experimental) | Ubuntu 24.04, x86_64 or ARM64 | Quick installer, `.deb` or AppImage |

On macOS, install the desktop app with Homebrew:

```bash
brew install --cask muxy-app/tap/muxy
```

For the other options, download from the
[latest release](https://github.com/muxy-app/muxy/releases/latest) and follow the
guide linked for your platform. Browser panes, the Quick Terminal, remote servers
over SSH and some extensions are not available on Windows yet.

To install only the `muxy` CLI and server on macOS or Linux:

```bash
brew install muxy-app/tap/muxy-cli
```

[Getting started](docs/user-guide/getting-started.md) also covers the CLI install
script, updates, [beta builds](docs/user-guide/getting-started.md#beta) and
[upgrading from 1.x](docs/user-guide/getting-started.md#upgrading-from-muxy-1x).

## Documentation

Read the docs at [muxy.app/docs](https://muxy.app/docs) or in [`docs/`](docs/README.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and checks, and
[SECURITY.md](SECURITY.md) to report a vulnerability.

## License

[Apache 2.0](LICENSE). Code contributed before the switch from MIT remains under the MIT License; see [NOTICE](NOTICE).
