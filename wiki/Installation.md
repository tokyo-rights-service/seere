# Installation

**[Windows preview 0.1.5-preview.11](https://github.com/tokyo-rights-service/seere/releases/tag/v0.1.5-preview.11)** includes x64 and ARM64 installers and SHA-256 checksums.

**[Mac preview 0.1.5-preview.13](https://github.com/tokyo-rights-service/seere/releases/tag/v0.1.5-preview.13)** is signed with the Developer ID of Tokyo Rights Service KK. and notarized by Apple. [Install on macOS](#macos).

Both previews display version 0.1.5 and require manual updates. After installation, [choose your language](Home.md#choose-your-language) or use the system default.

Both Windows installers are unsigned. Windows may warn about an unknown publisher or block installation. Keep Windows protections enabled and test with copies of trusted, non-sensitive data.

## Choose the package for your computer

| Computer | Package | Checksum |
| --- | --- | --- |
| 64-bit Windows on Intel or AMD | [Download x64](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-x64-setup.exe) | [x64 SHA-256](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-x64-setup.exe.sha256) |
| Windows on Arm | [Download ARM64](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-arm64-setup.exe) | [ARM64 SHA-256](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.11/seere-0.1.5-preview.11-windows-arm64-setup.exe.sha256) |
| Mac with Apple silicon | [Download DMG](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.13/seere-0.1.5-preview.13-macos-arm64.dmg) | [DMG SHA-256](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.13/seere-0.1.5-preview.13-macos-arm64.dmg.sha256) |

On Windows, check **Settings → System → About → System type**. The installer checks the native processor, so choose ARM64 on an Arm PC even if you can run x64 programs.

## Windows

Run the installer under your normal account and start seere from the Start menu. To remove the app, search for **seere** in **Settings → Apps → Installed apps** and choose **Uninstall**.

If you tried an older NSIS test installer, close seere and uninstall that test version once before switching to the update-enabled installer. If you used a development ZIP, retire any shortcuts to that folder. Keep unrelated files and your original data.

## macOS

1. Open the Apple menu and choose **About This Mac**. Look for an Apple M-series chip. Intel Macs are unsupported.
2. [Download seere for Mac](https://github.com/tokyo-rights-service/seere/releases/download/v0.1.5-preview.13/seere-0.1.5-preview.13-macos-arm64.dmg) and open `seere-0.1.5-preview.13-macos-arm64.dmg` from your Downloads folder.
3. Drag **seere** onto the **Applications** shortcut in the disk image window. Wait for the copy to finish.
4. In Finder, eject the **seere** disk image. Open **Applications** and double-click **seere**.
5. If macOS asks whether to open an app downloaded from the internet, click **Open**.

To update, quit seere and repeat the steps with the newer DMG. Choose **Replace** when Finder asks. To uninstall, quit seere and move it from **Applications** to the Trash.

## Updates

Check the [Releases page](https://github.com/tokyo-rights-service/seere/releases) for new previews. The following steps apply to future releases with built-in updates.

1. Click the settings gear and open **About seere** to see the installed version. Select **Check for updates**. To enable automatic checks, select **Automatically check for updates at startup (once a day at most)**. This option starts off and can be disabled at any time.
2. When a newer version appears, review the changes. In an update-enabled installation, choose **Download update**. Source and manual-only builds offer the official download page instead.
3. Finish any work and export the results you want to keep. Close other instances. **Update and restart** closes the open tabs and clears their filters. Choose **Later** to keep working.

Checking connects to seere.rights.tokyo. Downloads use GitHub. The services receive normal network information such as your IP address. The app sends no filenames, paths, table data or search terms. You can open and analyze local files offline. If an update is unavailable, keep using the installed version and retry later.

## Try the source build

Follow the [build instructions](https://github.com/tokyo-rights-service/seere#build-from-source) for the required tools. From the project root, run the following command to start seere with two small tables.

```sh
cargo run --locked -- examples/left.csv examples/right.csv
```

Continue with [Comparing tables](Comparing-tables.md).
