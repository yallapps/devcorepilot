# Release, signing & notarization

Releases are built by `.github/workflows/release.yml` on tag push (`v*`), producing a **draft**
GitHub release with:

| Platform | Artifacts |
|---|---|
| Windows x64 | NSIS installer (`.exe`), MSI |
| macOS Apple Silicon | `.dmg`, `.app` (aarch64) |
| macOS Intel | `.dmg`, `.app` (x86_64) |
| Linux x64 | AppImage, `.deb` |

## Steps

1. Bump the version in `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`.
2. Update `CHANGELOG.md`.
3. `git tag vX.Y.Z && git push --tags`.
4. Review the draft release, test installers on each OS, then publish.

## Code signing (required for production)

### Windows
Unsigned installers trigger SmartScreen warnings. Options:
- An OV/EV code-signing certificate, configured through `bundle.windows.certificateThumbprint`
  (local signing) or a `signCommand` (e.g. Azure Trusted Signing / a cloud HSM) in `tauri.conf.json`.

### macOS
Unsigned apps are blocked by Gatekeeper. Requires an Apple Developer ID Application certificate and
notarization. Configure these repository secrets (consumed by `tauri-action`):
`APPLE_CERTIFICATE` (base64 .p12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`,
`APPLE_ID`, `APPLE_PASSWORD` (app-specific password), `APPLE_TEAM_ID`.

### Linux
AppImage and `.deb` are not signed by default. Optionally sign the AppImage with GPG
(`SIGN=1` + key) and publish checksums.

## Auto-update
Not enabled in v0.1. When added, use `tauri-plugin-updater` with a signing key pair; never ship an
updater without signature verification.
