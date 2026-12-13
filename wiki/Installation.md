# Installation

**v0.1.3 is still a draft.** The steps below describe the planned packages. Check [GitHub Releases](https://github.com/tokyo-rights-service/seere/releases) for published downloads, signing status and any platform-specific limitations.

## Choose the package for your computer

| Computer | Planned package |
| --- | --- |
| Intel or AMD PC running 64-bit Windows | Windows x64 installer (`.exe`) |
| Windows on Arm | Windows ARM64 installer (`.exe`) |
| Mac with Apple silicon | macOS ARM64 disk image (`.dmg`) |

On Windows, check **Settings → System → About → System type**. The installer checks the native processor, so choose ARM64 on an Arm PC even if you can run x64 programs. On a Mac, check **About This Mac** for an Apple chip.

## Windows

Run the installer under your normal Windows account. It installs seere for that user in `%LOCALAPPDATA%\Programs\seere` and creates a Start menu shortcut. If the package includes `duckdb.dll`, leave it beside `seere.exe`.

To update, close seere and run the newer installer for the same processor. If setup reports a conflict, inspect the installation folder and Start menu shortcut before trying again. Keep any unrelated files you find. To remove the app, search for **seere** in **Settings → Apps → Installed apps** and choose **Uninstall**.

## macOS

Open the disk image and drag **seere.app** into **Applications**. Eject the disk image and open seere from Applications. Quit the app before replacing it with a newer copy or moving it to the Trash.

## Try the source build

Follow the [build instructions](https://github.com/tokyo-rights-service/seere#build-from-source) for the required tools. From the project root, run the following command to start seere with two small tables.

```sh
cargo run --locked -- examples/left.csv examples/right.csv
```

Continue with [Comparing tables](Comparing-tables.md).
