# YoRHa Spoofer

A macOS port of [devAxri/Discord-Game-Spoofer](https://github.com/devAxri/Discord-Game-Spoofer),
written in Rust. It makes Discord think you are playing a game, without installing it,
mainly for Discord Quests that need a game running.

![The spoofer window](docs/window.png)

It is not affiliated with Discord. Spoofing activity may break Discord's terms; use it at your own risk.

## How it works

Discord's desktop client downloads the list of detectable games from
`https://discord.com/api/v10/applications/detectable`. Desktop games have executable
entries such as `win64/foo-win64-shipping.exe` (win32) or `hearthstone.app` (darwin).

Search by name, alias, Discord application ID, or Xbox product ID in the window or CLI.
YoRHa prefers a desktop executable. For Xbox-listed games without one, **Use Steam ID**
uses Discord Phoenix's Steam folder detection if the catalog also lists a Steam ID.
This shows desktop game activity, not Xbox presence.

Games with neither option, such as Grand Theft Auto VI, use **Registered Games**. YoRHa
adds its stand-in to Discord Phoenix's Registered Games list, stored as an override in
`~/Library/Application Support/discord/phoenix/device_prefs.json` that maps the stand-in
to the game's application ID. Phoenix reads that file only when it starts, so the first
**Register** quits Discord, adds the entry, and opens Discord again. This ends any call
you are in. After that, the game starts like any other. YoRHa backs up the previous file to
`~/Library/Application Support/YoRHa/spoofer/discord-device_prefs.backup.json`. To remove
the entry, delete it in Discord under Settings → Registered Games.

For Steam ID detection, keep Steam closed. YoRHa creates temporary library metadata
under `~/Library/Application Support/Steam` and in the game's YoRHa folder. It refuses
to use an existing Steam directory, including one used by another stand-in. Stop the
stand-in or quit YoRHa normally to remove the metadata. A force quit can leave files behind.

Both Discord clients match **every** entry, win32 and darwin alike, against the
lower-cased path of a running program ending with that name. So Windows-only quest
games can be matched on a Mac too.

- **Classic (Electron) client:** its native process observer checks every process.
  (The `setObservedGamesCallback` path in its web bundle applies no `os` filter before
  calling `setObservedGamesCallback2`.)
- **Phoenix (native) client:** it only checks the apps in `NSWorkspace.runningApplications`
  whose activation policy is *regular*, the kind with a Dock icon. A background
  (accessory) process at the right path is ignored. This was found by testing
  Discord 2.0.101321 and reading its binary.

For each game you start, the spoofer:

1. picks an executable entry (or the one you click),
2. copies the small `spoof-stub` binary to
   `~/Library/Application Support/YoRHa/spoofer/games/<app id>/<entry path>`,
3. runs it. The stub is a regular AppKit app with a small window, like the upstream's
   `blank_window.exe`. It shows a Dock icon while it runs, because Phoenix only
   detects regular apps.

A stand-in left over from an older version is replaced when its contents differ from
the current stub.

Entry kinds:

| Entry | Stand-in |
| --- | --- |
| `dir/game.exe` (win32) | plain file at `…/<id>/dir/game.exe` |
| `name.app` (darwin) | real bundle `…/<id>/name.app/Contents/MacOS/name` with an `Info.plist`, so it registers with LaunchServices |
| `>java` + `arguments` | file `…/<id>/java`, started with those arguments |

The auto-pick prefers non-launcher win32 paths, then other plain paths, then `.app`
bundles, then exact-name entries. Launcher entries come last because a launcher does not count as playing.

Stand-ins stop when you press STOP or close the window. They also exit on their own
within a second if the spoofer dies.

## The window

The window follows the rest of the YoRHa desktop: a bone field with a faint hex grid,
bracket and diamond markers, and Avenir Next and Cascadia Code read from the system
(egui's own fonts are used if those are missing).

- **Radar.** Every running stand-in is a blip with its name. The sweep turns while
  something runs, spins while the list downloads, and rests when idle. The read-outs
  (status, uptime, links, catalog size, source) are live values.
- **List.** Up and Down move through the results.
- **Details.** Unusable entries are struck through; hover one for the reason. COPY puts
  the stand-in path on the clipboard. A running game gets an ACTIVE stamp.
- **Running.** Each card has a timer ring that fills once a minute, the pid and STOP.

Animation runs at about 30 fps only while the window is focused and something is running
or loading. Otherwise the window repaints once a second, or not at all.

| Nothing selected | Log open |
| --- | --- |
| ![Empty state](docs/ui-empty.png) | ![Log](docs/ui-log.png) |

## Tech stack

- Rust 2024 edition, Cargo
- [eframe/egui](https://github.com/emilk/egui) 0.37 for the window, using the YoRHa light palette
- `assets/beacon.png`: the empty-state line art, generated with Codex and kept as an alpha mask
- [objc2](https://github.com/madsmtm/objc2) AppKit bindings for the stub
- `ureq` for HTTP, `serde_json` for the catalog

## Setup and run

```bash
cargo build --release
```

```bash
target/release/yorha-spoofer
```

The command line works without the window:

```bash
target/release/yorha-spoofer search hearthstone
```

```bash
target/release/yorha-spoofer start 356875890958925834 --minutes 15
```

For a result marked **Steam ID**, opt in explicitly:
```bash
target/release/yorha-spoofer start "Forza Horizon 6" --steam
```

For a result marked **Registered Games**, `--register` adds it to Discord the first time:
```bash
target/release/yorha-spoofer start "Grand Theft Auto VI" --register
```

`start` takes a Discord application ID, Xbox product ID, or exact name. If two listings
share a name, the desktop listing takes priority. Its options are `--exe <n>` to choose
an entry from `search`, `--minutes <m>` to stop automatically, and `--no-window`.
`refresh` downloads the list again.

To build an app bundle in `dist/`:

```bash
scripts/bundle.sh
```

To pack that bundle into a DMG in `dist/`:

```bash
scripts/dmg.sh
```

## Releases

Each release on GitHub has `YoRHa-Spoofer-<version>-macos-arm64.dmg` attached, for Apple Silicon Macs.
Open it and drag `YoRHa Spoofer.app` onto the Applications shortcut.

The app has an ad-hoc signature only, not an Apple Developer ID, so macOS blocks it the
first time. Open it once, then allow it in System Settings → Privacy & Security → Open Anyway.
Or clear the download flag:

```bash
xattr -dr com.apple.quarantine "/Applications/YoRHa Spoofer.app"
```

To cut a release, bump `version` in `Cargo.toml` through a PR, then tag the merge on `main`:

```bash
git tag v0.1.0 && git push origin v0.1.0
```

The Release workflow checks that the tag matches `Cargo.toml`, runs the tests, builds the bundle
and the DMG, and publishes the release with the DMG attached.

## Environment variables

None are needed. The spoofer sets two for the stub: `YORHA_SPOOF_TITLE` and `YORHA_SPOOF_WINDOW`.

## Data

- `~/Library/Application Support/YoRHa/spoofer/detectable.json` holds the cached catalog.
  It refreshes after 24 hours, and a stale copy is used when offline.
- `~/Library/Application Support/YoRHa/spoofer/games/` holds the stand-ins.
  You can delete it at any time. Registered Games entries keep working, because starting
  the game recreates its stand-in at the same path.
- `~/Library/Application Support/YoRHa/spoofer/discord-device_prefs.backup.json` is
  Discord's settings file as it was before the last registration.

## Differences from the upstream

- The version check against the upstream's GitHub releases was dropped.
- Entries are placed per application id, which avoids collisions between games.
- Path checks are tuned for macOS: `~` and `...` inside names are allowed, while
  `..` components, absolute paths, backslashes and symlink escapes are refused.
- `.app` and `>name` entries are supported, not only win32 paths.

## Tests

```bash
cargo test
```
