# Packaging seere

The app version comes from `Cargo.toml`. Build from a clean checkout with the locked Rust dependencies. Use a fresh staging directory per CPU. Keep all generated packages in `builds/`.

## Windows

Use a Linux build host with NSIS 3, LLVM-MinGW, Python 3, Rust and the matching Windows GNU LLVM target. Install the target with `rustup target add aarch64-pc-windows-gnullvm` or `rustup target add x86_64-pc-windows-gnullvm`. Put the target-prefixed clang, windres and LLVM tools on PATH. Set Cargo's target linker to the corresponding MinGW clang and the target-specific CC, CXX and AR variables for native build scripts.

Download the matching [DuckDB 2.0.1 shared libraries](https://github.com/duckdb/duckdb/releases/tag/v2.0.1). Verify the archive digest against the release. Set `DUCKDB_LIB_DIR` to its extracted directory containing duckdb.dll and duckdb.lib.

```sh
bash packaging/windows/package.sh arm64
# For an x64 toolchain and x64 DuckDB directory
bash packaging/windows/package.sh x64
```

Pass additional notice files as repeated `--extra PATH` arguments after the architecture. Check the compiler and installer notices as well as the dependency report. The setup installs for the current user and checks the native CPU. Test fresh installation, upgrade, launching and removal on each native architecture. These scripts do not sign Windows executables.

## Apple silicon

On an Apple silicon Mac with Xcode command line tools, Rust, and Python 3, run the following from the project root.

```sh
rustup target add aarch64-apple-darwin
bash packaging/macos/build.sh
python3 tools/notices.py aarch64-apple-darwin
bash packaging/macos/package.sh
```

The default is an ad hoc signed app inside an unsigned DMG for testing.
For a manual-update release, replace the last command above with the following
steps. Set `SEERE_APP_IDENTITY` to the full Developer ID Application name from
`security find-identity -v -p codesigning` and `SEERE_NOTARY_PROFILE` to the
exported name of a Keychain profile created with `xcrun notarytool store-credentials`.

```sh
set -e
bash packaging/macos/package.sh --sign "$SEERE_APP_IDENTITY"
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
file="seere-$version-macos-arm64.dmg"
bash packaging/macos/notarize.sh "builds/$file"
(cd builds && shasum -a 256 "$file" > "$file.sha256")
```

The notarization script submits the signed image to Apple, requires acceptance,
staples the ticket in place and checks Gatekeeper for the image and the app.
If authentication fails, fix the profile and resume from the notarization step.
If the wait is interrupted after upload, pass the printed submission UUID as
the second argument to `notarize.sh` with the same DMG to resume without uploading again.
Generate checksums only after stapling. Test installation on a clean Mac before
distribution. For automatic updates, use the [Velopack instructions](velopack/README.md).

The manual GitHub Actions workflow builds and tests the app. It only attaches a test DMG and checksum to an existing GitHub release draft whose version and target commit match the checkout. Replace both with the notarized image and its checksum before publishing.

## Before publication

Review dependency and artwork permissions, sign packages, verify checksums, and test on fresh machines. Verify local data stays local, sample totals match, and updates preserve unrelated files. Include known limitations in the release notes. Keep the signing material, private inputs, working databases, and test logs out of version control.
