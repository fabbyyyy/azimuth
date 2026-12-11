# Releasing Azimuth

Azimuth builds and publishes desktop installers (macOS, Windows, Linux) and standalone CLI binaries automatically via GitHub Actions ([`.github/workflows/release.yml`](../.github/workflows/release.yml)).

## Cutting a Release

1. Update the version across `Cargo.toml`, `apps/desktop/package.json`, and `apps/desktop/src-tauri/tauri.conf.json`:

   ```bash
   python3 scripts/bump-version.py 0.1.0
   cargo check --workspace
   ```

2. Commit the version bump on a branch, merge into `main`, and push a matching `v*` tag:

   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```

   Tags with a hyphen (e.g. `v0.1.0-beta.1`) are automatically marked as GitHub pre-releases.

3. GitHub Actions builds all targets in parallel, generates `SHA256SUMS` and the `azimuth.rb` Homebrew Cask formula, uploads all assets, and publishes the GitHub Release.

## Artifacts Produced

| Asset | Platform |
| --- | --- |
| `Azimuth-<ver>-macos-arm64.dmg` | macOS Apple Silicon (M1–M4) |
| `Azimuth-<ver>-macos-x64.dmg` | macOS Intel (x64) |
| `Azimuth-<ver>-windows-x64-setup.exe` | Windows x64 (NSIS installer, per-user) |
| `Azimuth-<ver>-windows-x64.msi` | Windows x64 (MSI installer) |
| `Azimuth-<ver>-linux-x86_64.AppImage` | Linux x86_64 portable AppImage |
| `Azimuth-<ver>-linux-amd64.deb` | Debian / Ubuntu package |
| `azimuth-cli-<ver>-<os>-<arch>.tar.gz` / `.zip` | Standalone `azimuth` CLI |
| `SHA256SUMS` | SHA-256 checksums for all assets |
| `azimuth.rb` | Homebrew Cask formula for macOS |

## Setting Up the Homebrew Tap (Optional, Free)

To let macOS users install Azimuth via `brew install --cask fabbyyyy/tap/azimuth`:

1. Create a public GitHub repository named `fabbyyyy/homebrew-tap` with an empty `Casks/` folder.
2. Create a fine-grained Personal Access Token with **Contents: Read and write** access scoped only to `fabbyyyy/homebrew-tap`.
3. Add it as a repository secret named `HOMEBREW_TAP_TOKEN` in `fabbyyyy/azimuth`.

Once configured, every non-prerelease tag automatically updates `Casks/azimuth.rb` in `fabbyyyy/homebrew-tap` with the new version and SHA-256 checksums.

## Code Signing & Notarization (Optional)

Releases work out of the box without any signing certificates (unsigned open-source builds). Users can bypass macOS Gatekeeper once with `xattr -cr /Applications/Azimuth.app` (or `brew install --cask --no-quarantine fabbyyyy/tap/azimuth`), and Windows SmartScreen via **More info → Run anyway**.

If you later add an Apple Developer Program account ($99/year), add these GitHub Actions secrets and macOS builds will sign and notarize automatically without editing the workflow:

- `APPLE_CERTIFICATE` — base64-encoded `.p12` Developer ID Application certificate
- `APPLE_CERTIFICATE_PASSWORD` — password for the `.p12`
- `APPLE_SIGNING_IDENTITY` — e.g. `Developer ID Application: Your Name (TEAMID)`
- `APPLE_API_KEY`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` (App Store Connect API key for notarization; alternatively `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`)
