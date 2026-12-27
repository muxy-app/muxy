# Extensions Overview

> **New here?** Start with [Get started](get-started.md).

An extension is a web project that adds to the desktop app: tabs, panels,
popovers, a sidebar, top bar, rail, and status bar items, palette commands,
shortcuts, background logic, and app languages. You build it with any web
tooling and Muxy loads the build output.

Most extensions made for Muxy 1.x work unchanged. A few 1.x features are not
available yet; see [Coming from 1.x](get-started.md#coming-from-1x).

## Where code runs

| Where | What it is | API |
| --- | --- | --- |
| **Pages** | Tabs, panels, popovers, the sidebar, and modal web views. WebKit views or, on Windows, Edge WebView2, alive while hidden. | `window.muxy`, async (Promises) |
| **Scripts** | A `runScript` command. Runs once on its own thread, in JavaScriptCore or, on Windows, Edge WebView2. | `muxy`, synchronous |
| **Background** | The optional `background` script. Runs while the extension is enabled. Receives events. | `muxy`, synchronous |

Not every API exists everywhere. See the [API reference](api.md#availability).

File, Git, and `exec` work runs on the project's server, so it works the same
for local and remote projects. Web requests run in the desktop app.

## Pages

| Page | What's in it |
| --- | --- |
| [Get started](get-started.md) | Build, load, and debug an extension |
| [Manifest](manifest.md) | `package.json` fields |
| [Permissions](permissions.md) | Permissions and runtime prompts |
| [API reference](api.md) | Every `muxy` namespace and where it is available |
| [Events](events.md) | Workspace events and extension messages |
| [Tabs](tabs.md) | Tab types, file openers, page data, and theme |
| [Panels](panels.md) | Panels, popovers, and the sidebar |
| [Bar items](bar-items.md) | Top bar, rail, and status bar items |
| [Commands](commands.md) | Palette commands, shortcuts, and scripts |
| [Dialogs](dialogs.md) | Dialogs, pickers, and modal web views |
| [Files](files.md) | Reading and writing project files |
| [Git](git.md) | Repository, branches, pull requests, and worktrees |
| [Localizations](localizations.md) | Language packs |
| [Contributing](contributing.md) | Publish to the marketplace |
| [Marketplaces](marketplaces.md) | Add other marketplaces, or host your own |

## Where extensions live

Installed extensions live in the `extensions/<name>/` folder of Muxy's
[profile folder](../features/server.md#files). Each is the build output, with
`package.json` at its root.

**Extensions** at the bottom of the sidebar offers **Create Extension…**, which
[hands the work to an agent](agents.md), and **Manage Extensions**, which opens
**Settings → Extensions**. There, **Installed** lists them with their
permissions, settings, and logs; **Browse** installs from the marketplace.
Extensions start disabled after installing or loading. The one exception is
**Install & Continue** in the [welcome tour](../product/app-model.md#welcome-tour),
which installs and enables the ticked extensions, Files and Git by default, with
their permissions listed.

Muxy checks installed marketplace extensions for updates at startup, every six
hours while it stays open, and when you open **Settings → Extensions**. A dot on
**Extensions** at the bottom of the sidebar marks available updates. They appear
in the installed list. Use **Check for updates** on the **Installed** tab to
check again at any time; the page shows the result or an error if the check
fails. Use **Update all** or an extension's update controls to install updates.
Unpacked development extensions are excluded from these checks.

## Security

- **Declared permissions.** Most API calls need a
  [permission](permissions.md) in the manifest. Web requests, dialogs, and
  events need none.
- **Runtime prompts.** Running programs, typing into terminals, writing files or
  Git, web requests, and deleting projects ask the user first.
- **Declared events.** An extension only receives the workspace events it
  lists in its manifest.
- **Own files only.** Pages load only from the extension's own folder.
- **Verified installs.** Marketplace packages are checked against their listing
  before they are installed.
