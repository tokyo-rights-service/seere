# Update-enabled builds

These scripts create local candidates for testing the updater. They never upload
assets, publish a release or activate downloads. The [legacy packages](../README.md)
remain available as a build option. Do not ship both installer formats for a
single release.

## Prerequisites

- Start at the repository root on the matching [build host](../README.md).
  Install the [.NET SDK](https://dotnet.microsoft.com/download) on that build
  host and use the same Velopack version as the Rust dependency.
  The pinned prerelease supports zip 9. Keep the Rust crate and CLI in sync
  when moving back to a stable Velopack release.
- Set `SEERE_UPDATE_PUBLIC_KEY` to the 64 hexadecimal digits of the Ed25519
  **public** key used to verify release announcements. Use the same key for all
  three targets and both versions in an upgrade test. Keep test and production
  keys separate. The signing key does not belong on the build host.
- Choose a fresh `SEERE_PACKAGE_DIR` for each release or retry. The default is
  `builds/velopack`. Each target has a subdirectory. Existing output is refused.
- For release candidates, set `SEERE_PUBLIC_RELEASE=1`. This requires signing
  options and enables the strict dependency notice check. Verify the actual
  signatures separately before distribution.

```sh
dotnet tool install --tool-path "$PWD/.local-tools/vpk" vpk --version 1.3.39-g8d2844f
export PATH="$PWD/.local-tools/vpk:$PATH"
```

## Windows

Use the Linux cross-build environment described in the legacy instructions.
Configure the Rust target linker, compiler and `DUCKDB_LIB_DIR` for **each**
architecture before running its command. Supply the compiler runtime notices
via `--extra`. Velopack replaces NSIS for these builds.

```sh
bash packaging/velopack/package.sh windows-x64 --extra /path/to/LLVM-NOTICE.txt
# Switch the build environment to ARM64 before running the next command.
bash packaging/velopack/package.sh windows-arm64 --extra /path/to/LLVM-NOTICE.txt
```

For production, set `SEERE_WINDOWS_SIGN_TEMPLATE` to a trusted [Velopack
signing command](https://docs.velopack.io/packaging/signing) containing
`{{file}}` that signs and timestamps each supplied file. Use a signing service
or local signing wrapper. Keep private material out of arguments and logs.
Without that setting the output is for local tests only. Check the publisher
and timestamp on all executables, including the installation helper.

## Apple silicon

On a native Apple silicon Mac with Xcode tools, run the following command.
Use a dedicated checkout because the existing Mac scripts share intermediate
files under `target` and `builds`.

```sh
bash packaging/velopack/package.sh macos-arm64
```

Set `SEERE_APP_IDENTITY` to an installed Developer ID Application identity
and `SEERE_NOTARY_PROFILE` to a configured notarytool keychain profile for a
release build. That mode submits the packaged app and the final disk image to
Apple for notarization. The default mode requests ad hoc signing for local
tests only. The script builds the DMG from Velopack's portable ZIP so that
the first installation and the update package both include UpdateMac and
the version metadata. Verify the resulting DMG and installed application
on macOS before approving a release.

## Outputs

| Target | Channel | User download |
| --- | --- | --- |
| `windows-x64` | `win-x64-stable` | `seere-VERSION-windows-x64-setup.exe` |
| `windows-arm64` | `win-arm64-stable` | `seere-VERSION-windows-arm64-setup.exe` |
| `macos-arm64` | `osx-arm64-stable` | `seere-VERSION-macos-arm64.dmg` |

Each directory also contains `seere-VERSION-CHANNEL-full.nupkg`, the upstream
`releases.CHANNEL.json` index and SHA-256 files. Keep the original full package
filename. The app uses the site's signed announcement to select its full package.
The Velopack index is a build record and does not enable updates on its own.

## Installation and validation

1. Use test accounts on native Windows x64, Windows ARM64 and Apple silicon.
   Close every running instance. On Windows uninstall a previous **NSIS** test
   build once before installing the new setup. Retire shortcuts to old ZIPs.
   On Mac copy seere.app into Applications and eject the disk image.
2. Open CSV and XLSX samples in version A. Confirm that version B is offered
   only on the corresponding channel in a controlled release rehearsal.
   Never point the public site at trial builds. Defer once, then apply with
   work completed and all other instances closed.
3. Check that version B restarts, both samples still open, and the previous
   shortcuts launch the new app. Check offline use, permission failures,
   interrupted transfers, rejection of altered files and recovery from an
   unsuccessful restart. Test removal and preserve unrelated files.
4. Record native test results, signed file verification and license review.
   Prepare a draft only. Announce the new version after approval and anonymous
   download checks for all three installation files and all three full packages.

References include the [Rust integration](https://docs.velopack.io/getting-started/rust),
[Windows cross-compilation](https://docs.velopack.io/packaging/cross-compiling),
[macOS package layout](https://docs.velopack.io/packaging/operating-systems/macos)
and [release channels](https://docs.velopack.io/packaging/channels).
