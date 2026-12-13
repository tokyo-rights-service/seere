# Stable downloads and application updates

The [download section](https://seere.rights.tokyo/#download) and the app read `/updates/stable.json` on the official site. The initial file is `{"schema":1,"status":"pending"}`. Keep it pending until a release is approved. The website asks the browser for platform hints locally and offers three explicit choices. It constructs direct links to the exact versioned installers on GitHub. It never needs an API token. Ordinary clicks recheck availability before navigation.

## Prepare a release

1. Follow the [updater build instructions](velopack/README.md). Keep the **same** trusted Ed25519 public key across versions. Keep its private counterpart offline. Separately verify platform signing and Apple notarization, licensing and upgrade tests on all supported systems. The legacy workflow produces a manual-update build. The Apple Silicon updater test workflow generates local test artifacts only.
2. Stage three installers and the three matching full packages in a GitHub release draft at the same commit. Attach SHA-256 files. Use the original full package names. Do not activate a draft. Wait for approval before publishing. This project does not automate that decision.
3. Once approved and published, check that each installer can be downloaded anonymously, opens, and matches the signed build. Keep all six files under `builds/velopack/<target>/`. Use a short UTF-8 plain-text summary in Japanese in `builds/notes.txt`.
4. With Python 3.11+ and the cryptography package installed, run the following command from the project root. Replace the example version with the published version. The tool reads the public GitHub API without credentials and matches every file's size and SHA-256 digest. It refuses drafts and prereleases. It does not attest OS signatures.

```sh
python3 tools/update_feed.py 0.1.4 --notes builds/notes.txt --output builds/announcement.json
```

5. Review the exact contents, including the expiration time. Use your offline Ed25519 signer to sign the exact bytes of `announcement.json` without a trailing newline. Return only the detached 64-byte binary signature in `builds/announcement.sig`. Supply the same public key used at build time. The finalization command rechecks the public assets and verifies the signature.

```sh
python3 tools/update_feed.py 0.1.4 --notes builds/notes.txt --unsigned builds/announcement.json \
  --signature builds/announcement.sig --public-key "$SEERE_UPDATE_PUBLIC_KEY" --output builds/stable.json
```

6. Review the result and copy it to `site/updates/stable.json` in a release change. Update the guide and site status together. After Cloudflare deploys the change, check the four site languages, each direct download and an installed previous version. Only the website feed needs deployment to announce a new version. The updater never retrieves a release list or runs a server-supplied URL.

## Controls and recovery

The default validity is 90 days. Renew before expiration even if the current version stays the same. The command creates new output files and refuses to overwrite existing files. Archive previous outputs away from the repository. Use the same procedure with the released files and a new expiration. To suspend distribution, deploy `{"schema":1,"status":"paused"}`. Check that the download section no longer offers links. This cannot revoke files already downloaded, bookmarked GitHub links or an update that already started. Ship fixes with a higher version. To rotate the signing key, first distribute a tested transition build signed using the old release key, with the new public key embedded. Plan manual reinstalls for clients missing the transition.

The site trusts HTTPS and the reviewed deployment. App builds with a public key also verify the Ed25519 signature over compact UTF-8 JSON with recursively sorted keys, omitting the top-level signature field. The updater compares three numeric version components and checks the platform, architecture, channel, package name, size and SHA-256. Full packages are staged locally. The app checks the digest and the live announcement again after the user requests restart. A source build without the public key can only direct users to the official site.

## Offline tests

```sh
cargo test --locked --no-default-features --features updater
python3 tools/test_update_feed.py
node tools/test_download.mjs
```

Use the dynamic DuckDB build environment for the Rust tests. The Python test generates an ephemeral signing key in memory. The web test requires Playwright and Chromium. All fixtures stay local. To check the deployed channel manually, run `cargo test --locked --no-default-features --features updater updates::tests::live_feed -- --ignored --exact --nocapture`.
