# Releasing

Packages are built by hand. A script signs them and writes the files the in-app updater needs.

## How updates reach users

At startup, unless it is turned off in **Settings → General**, the app downloads `latest.json`
from the newest published release on GitHub and compares its version with its own. If the user
accepts the update, the app downloads the package type it was installed from, checks its
signature against the public key it was built with, installs it and restarts. The code is in
`chess_browser_gui/src-tauri/src/updates.rs`.

- Copies built from source or repackaged by a distribution can't replace themselves. They get a
  link to the release page instead.
- `.deb` and `.rpm` packages ask for an administrator password.
- Versions up to 0.1.0 have no updater, so their users have to install the next version
  themselves.

## Once: create the signing key

```sh
pnpm -C chess_browser_gui tauri signer generate -w ~/.tauri/chess_browser.key
```

Copy the contents of `~/.tauri/chess_browser.key.pub` into `plugins.updater.pubkey` in
`chess_browser_gui/src-tauri/tauri.conf.json` and commit it. The public key is not a secret.

**Back up the private key and its password somewhere safe, and never commit them.** Installed
copies accept only updates signed with this key. If it is lost, every user has to reinstall by
hand; if it leaks, someone else can sign updates for them.

This key has nothing to do with Windows code signing. SmartScreen still warns about the
installers.

## For each release

1. Set the new version in `chess_browser_gui/src-tauri/tauri.conf.json` (the one the updater
   compares), and keep the `Cargo.toml` and `package.json` files in step.
2. Build the packages from that commit and put them in one folder, together with the archives of
   the command-line tool, under these names:

   ```text
   chess-browser_<version>_linux_x86_64.AppImage
   chess-browser_<version>_linux_amd64.deb
   chess-browser_<version>_linux_x86_64.rpm
   chess-browser_<version>_windows_x64-setup.exe
   chess-browser_<version>_windows_x64.msi
   ```

3. Write a few lines about the release in a text file. The update dialog shows them as plain
   text, without Markdown. Then sign the packages:

   ```sh
   pnpm -C chess_browser_gui release:prepare <folder> --notes <text file>
   ```

   This adds `latest.json` and `SHA256SUMS.txt` to the folder. It fails if a package is missing
   or if installed copies would refuse its signature. Don't rename or rebuild a package
   afterwards: run the script again instead.
4. Upload everything in the folder to a **draft** release tagged `v<version>`, and publish it
   when the upload is complete:

   ```sh
   gh release create v<version> --draft --title "Chess Browser <version>" <folder>/*
   ```

Publishing is what offers the update to everyone. The app always reads the newest published
release, so each one needs its own `latest.json`; without it, update checks fail until the next
release. Drafts and pre-releases are ignored.
