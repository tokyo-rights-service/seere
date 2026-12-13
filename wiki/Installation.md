# Installation

**The first public installer is in preparation.** Once it is available, use the [official download section](https://seere.rights.tokyo/#download). It links directly to the installer on GitHub. On supported browsers the recommended version is highlighted. You can always choose manually.

## Choose the package for your computer

| Computer | Planned package |
| --- | --- |
| Intel or AMD PC running 64-bit Windows | Windows x64 installer (`.exe`) |
| Windows on Arm | Windows ARM64 installer (`.exe`) |
| Mac with Apple silicon | macOS ARM64 disk image (`.dmg`) |

On Windows, check **Settings → System → About → System type**. The installer checks the native processor, so choose ARM64 on an Arm PC even if you can run x64 programs. On a Mac, check **About This Mac** for an Apple chip.

## Windows

Run the installer under your normal account and start seere from the Start menu. To remove the app, search for **seere** in **Settings → Apps → Installed apps** and choose **Uninstall**.

If you tried an older NSIS test installer, close seere and uninstall that test version once before switching to the update-enabled installer. If you used a development ZIP, retire any shortcuts to that folder. Keep unrelated files and your original data.

## macOS

Open the disk image and drag **seere.app** into **Applications**. Eject the disk image and open seere from Applications. Quit the app before replacing it with a newer copy or moving it to the Trash.

## Updates

1. Open **seere について** (About seere) to see the installed version. Select **更新を確認** (Check for updates). To check at startup at most once every 24 hours, enable **起動時に更新を自動で確認する**. This option starts off and can be disabled at any time.
2. When a newer version appears, review the changes. In an update-enabled installation, choose **更新をダウンロード** (Download update). Source and manual-only builds offer the official download page instead.
3. Finish any work and export the results you want to keep. Close other instances. **更新して再起動** (Update and restart) closes the open tabs and clears their filters. Choose **あとで** (Later) to keep working.

Checking connects to seere.rights.tokyo. Downloads use GitHub. The services receive normal network information such as your IP address. The app sends no filenames, paths, table data or search terms. You can open and analyze local files offline. If an update is unavailable, keep using the installed version and retry later.

## Try the source build

Follow the [build instructions](https://github.com/tokyo-rights-service/seere#build-from-source) for the required tools. From the project root, run the following command to start seere with two small tables.

```sh
cargo run --locked -- examples/left.csv examples/right.csv
```

Continue with [Comparing tables](Comparing-tables.md).
