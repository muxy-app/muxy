# Releasing Muxy for Windows

Muxy ships unsigned portable ZIPs for Windows 11 on x64 and ARM64 through
GitHub Releases. An unsigned release needs no signing account or notarization.

## Beta and stable

1. Merge release changes, then run **Release (Beta)** on `main`. The stable
   workflow rebuilds the selected beta commit and uses its publishing script.
2. Test the published beta on both architectures using the checks below.
3. Run **Release** on `main` with the tested `from_beta_tag`, stable `version`,
   `next_beta_version` and `draft: true`. A successful draft also advances
   `BETA_VERSION` on `main`.
4. Test the two stable ZIPs from the draft, then publish the draft as the
   latest release. The draft workflow skips **Update Homebrew Tap** and
   **Notify Discord**. Both accept the published tag for a manual run.

## Check the downloads

Use a clean Windows 11 x64 machine and a clean Windows 11 ARM64 machine,
without developer tools. If the first launch reports a missing `VCRUNTIME140.dll`,
install the matching Visual C++ v14 Redistributable from the
[Windows install guide](../../docs/user-guide/getting-started.md#windows-desktop-app)
and retry. Record the tag, whether the runtime was needed, and the result for each machine.

1. Download the native ZIP and `SHA256SUMS` from the same release in a browser.
   In the download directory, compare `Get-FileHash -Algorithm SHA256 .\muxy-*-windows-*.zip`
   with the entry for that filename. Extract the ZIP with Explorer.
2. From the extracted folder, check the publisher with
   `Get-AuthenticodeSignature .\*.exe | Select-Object Path,Status,SignerCertificate`.
   Expect `NotSigned` for an unsigned release. Record any SmartScreen prompt.
3. Run `muxy-app.exe`, create a project, change a setting and run
   `Write-Output 'Muxy works'` in a new terminal. In a separate PowerShell
   window, run `.\muxy.exe server status` and `.\muxy.exe project list` from the
   extracted folder. Confirm the server is running and the project appears.
4. Test the manual upgrade from the previous release of the same channel.
   Create a project and change a setting in the older build first. Save terminal
   work, close the sessions, quit the app and run `.\muxy.exe server stop` from
   the older folder. If sessions are still running, the command refuses to stop
   the server. Use `--force` only to end them. Replace the files, relaunch and
   confirm the project and setting survive and a new terminal works. For the
   first Windows stable, install it alongside the tested beta and check that
   each opens its own settings and projects.

## Apply for free code signing

1. A maintainer applies to SignPath Foundation with the
   [source repository](https://github.com/muxy-app/muxy), [license](../../LICENSE)
   and a [published Windows build](https://github.com/muxy-app/muxy/releases/tag/v2.6.0-beta.1406).
   Identify the committers, reviewers and release approvers and enable MFA for team
   access to GitHub and SignPath. The Foundation reviews each project. [Application](https://signpath.org/apply) ·
   [Foundation terms](https://signpath.org/terms)
2. Once accepted, link a **Code signing policy** from the project home page and
   download pages. Credit SignPath.io and SignPath Foundation, identify the
   people or teams in each role, and link the [privacy policy](../../PRIVACY.md).
   The Foundation appears as the publisher. [Policy requirements](https://signpath.org/terms)
3. Connect the SignPath project to GitHub.com as its trusted build system.
   Configure the artifact policy to sign only `muxy-app.exe`, `muxy.exe` and
   `muxy-server.exe` with product name `Muxy` and matching release versions.
   Give the release workflow a submitter API token, organization ID, project
   slug and signing policy slug. [GitHub integration](https://docs.signpath.io/trusted-build-systems/github)
4. In each GitHub-hosted Windows build, upload the three EXEs as a workflow
   artifact, submit its artifact ID and wait for maintainer approval. Confirm
   the signing request identifies the commit actually built. Stable promotion
   can check out an older commit than the workflow run's SHA. If those differ
   in the request, build the signing input on a release ref at the promoted
   commit. [Origin verification](https://docs.signpath.io/origin-verification/)
5. For signed releases, package only the returned EXEs. Require a valid
   Authenticode signature from SignPath Foundation and a trusted timestamp on
   every EXE before publishing either ZIP. Generate checksums from the final
   ZIPs, test a signed beta and update the installation guide's publisher notice.
