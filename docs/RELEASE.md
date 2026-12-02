# Release, signing & updates

Releases are built by `.github/workflows/release.yml` when a tag `v*` is pushed. It produces a
**draft** GitHub release on `yallapps/devcorepilot` with:

| File | Purpose |
|---|---|
| `DevCorePilot_X.Y.Z_x64-setup.exe` | Windows installer (NSIS, per user, no administrator rights) |
| `DevCorePilot_X.Y.Z_amd64.deb` | Linux package (Debian, Ubuntu) |
| `DevCorePilot_X.Y.Z_amd64.AppImage` | Linux, portable |
| `*.sig` | Update signature of each package |
| `latest.json` | Update manifest read by installed apps (Windows: NSIS; Linux: AppImage and deb) |
| `SHA256SUMS.txt` | Checksums of every package (computed by a final job) |

macOS comes back once validated on a real Mac. **Dry run:** run the workflow manually on a branch
(`gh workflow run Release --ref <branch>`): same builds, no release, packages kept as workflow artifacts.

## Steps

1. Bump the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. Move the `Unreleased` section of `CHANGELOG.md` under the new version.
3. Commit, then `git tag vX.Y.Z && git push origin vX.Y.Z` (tag pushes have not triggered workflows on this
   repository so far: then run `gh workflow run Release --ref vX.Y.Z`).
4. Wait for the Release workflow, download the installer from the draft, check it against
   `SHA256SUMS.txt`, install it on a clean profile and run a session.
5. Publish the draft. Installed apps see the update from then on: they read
   `releases/latest/download/latest.json`, and GitHub's "latest" never points to a draft or a
   pre-release.
6. Publishing starts **Record release** (`record-release.yml` → `yallapps/release-workflows` `ingest-tauri.yml@v1`):
   it checks the published files against `SHA256SUMS.txt`, writes `devcorepilot/latest.json` and `beta.json` on
   yallapps.github.io (Windows installer plus the Linux packages, keys from the platform registry) and waits until the
   site announces the new version. Needs the `YALLAPPS_BOT_KEY` secret. Dry run on a published release:
   `gh workflow run "Record release" -f tag=vX.Y.Z -f dry-run=true`.

## Update signature (required)

Updates are installed only if their signature matches the public key in `tauri.conf.json`
(`plugins.updater.pubkey`), and `requireSignedVersion` makes the app refuse a package whose signed
version differs from the version announced by `latest.json` (no forced downgrade to an old signed
build). Verified locally on 2026-11-29: a real 0.2.0 → 0.2.1 update, and a refused 0.2.2
announcement pointing to the 0.2.1 package.

- Private key (encrypted with a password): kept by the maintainer outside the repository
  (`%USERPROFILE%\.yallapps\devcorepilot-updater.key`); its password is in the Windows Credential
  Manager (`devcorepilot-updater-key`).
- GitHub secrets used by the workflow: `TAURI_SIGNING_PRIVATE_KEY`,
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
- **Keep a backup of both** (for example in a password manager). Losing them means installed
  copies can no longer be updated: a new key would require every user to reinstall by hand.

Local signed build (the password is read from the Credential Manager, never typed):
set `TAURI_SIGNING_PRIVATE_KEY` (key file content) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, then
`npx tauri build --bundles nsis`. To test an update without publishing, build with
`--config <file>` overriding `plugins.updater.endpoints` with a local server (and
`dangerousInsecureTransportProtocol: true` for `http://`); never ship such a build.

## Code signing of the installer

The update signature protects updates; the installer itself is not code-signed yet, so Windows
SmartScreen warns on first download. Options:
- **SignPath Foundation** (free for open-source projects; the repository is public under GPL-3.0):
  signs builds produced by the public GitHub workflow.
- An OV/EV certificate (`bundle.windows.certificateThumbprint` or a `signCommand`, e.g. Azure
  Trusted Signing).
- The Microsoft Store (MSIX, signed by the Store) — roadmap R.2.

### SignPath integration (once the application is accepted)

SignPath signs files produced by GitHub-hosted runners of this public repository (origin verified by
GitHub itself). The update signature must be computed on the **final, signed** installer, because
Authenticode signing changes the file. The release job then becomes:

1. `npx tauri build --bundles nsis` without the update signature (no `TAURI_SIGNING_*` here).
2. `actions/upload-artifact` of the installer (`archive: false`), then
   `signpath/github-action-submit-signing-request@v3` (`api-token` secret `SIGNPATH_API_TOKEN`,
   `organization-id`, `project-slug`, `signing-policy-slug`, `skip-decompress: true`,
   `output-artifact-directory`); an approver (organization owner) approves the request in SignPath.
3. `npx tauri signer sign` on the signed installer (secrets `TAURI_SIGNING_PRIVATE_KEY*`) → `.sig`.
4. Write `latest.json` (version, `windows-x86_64` and `windows-x86_64-nsis` → signature + download
   URL) and `SHA256SUMS.txt`, then create the draft release with `gh release create --draft`.

The installer is signed; the application executable inside it is not (signing it too requires signing
during the build, before the installer is made). Requirements to keep: every team member uses MFA on
GitHub and SignPath; the product name and version stay identical across builds; each release is
approved manually; the "Code signing policy" section of the README, linked from the download page and
release notes, carries the attribution "Free code signing provided by SignPath.io, certificate by
SignPath Foundation" once signing is active.

### macOS (when re-enabled)
Requires an Apple Developer ID Application certificate and notarization; `tauri-action` reads
`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`,
`APPLE_PASSWORD`, `APPLE_TEAM_ID`.

## How users get updates

Checking for updates contacts github.com, so it is **off until the user agrees** (asked once, or
Settings › Updates). When on, the app checks twice a day, downloads a new version in the
background and shows "Restart to update"; it never restarts on its own and the button is disabled
while an agent is working. With persistent sessions (the default), sessions keep running in the
session host during the update and are re-attached after the restart. "Check now" is always
available as an explicit action.

Note: Tauri's NSIS installer creates a desktop shortcut when it runs in passive mode (the mode
used for updates).
