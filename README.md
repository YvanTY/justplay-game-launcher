# JustPlay - Game Launcher

**Pick up any controller, choose any game, play it on any screen. Just play.**

JustPlay is a lightweight, controller-first game launcher for Windows with a PS5-style home
screen. Everything works from the couch with a gamepad: browsing your games, adding new ones,
choosing art, setting up controllers, picking the screen and the sound output. When a game
starts, the launcher gets out of the way and uses almost nothing until you come back.

## Download

- **[JustPlay-Setup.exe](https://github.com/YvanTY/justplay-game-launcher/releases/latest/download/JustPlay-Setup.exe)**
  (recommended): installs JustPlay with Start menu and desktop shortcuts, and offers the
  ViGEmBus driver so any controller works in Xbox-only games.
- **[JustPlay-portable.zip](https://github.com/YvanTY/justplay-game-launcher/releases/latest/download/JustPlay-portable.zip)**:
  nothing to install; unzip anywhere and run `JustPlay.exe`. It offers the ViGEmBus driver
  the first time a game needs it.

Windows 10 or 11, 64-bit. JustPlay isn't digitally signed yet, so Windows may show
"Windows protected your PC" the first time: click **More info**, then **Run anyway**.

## Why it exists

Launchers like Playnite start games well, but managing them with a controller means getting
up for the mouse. JustPlay was built the other way round: the gamepad comes first, and the
mouse and keyboard are there only as a fallback. It also takes care of the little things that
usually stop you from just playing: a cheap pad that games don't recognise, a game that opens
on the wrong screen, sound coming out of the wrong speakers.

## Features

- **PS5-style home:** tabs per platform, a row of games, full-screen background art,
  the game's logo, recently played cards and per-game music. PS3 games play their own menu
  music, as on the console; other games get the soundtrack of their Steam trailer, and
  Choose art lets you pick another trailer or no music (both need
  [ffmpeg](https://ffmpeg.org) installed).
- **All your games in one place:** PC games, PS3 games imported from RPCS3, and emulators set
  up from the launcher: pick the folder of PCSX2 (PS2), Ryujinx or yuzu (Switch), Dolphin
  (GameCube / Wii), DuckStation (PS1), PPSSPP (PSP) or Cemu (Wii U), then its games folder.
  Add PC games by scanning a drive or a folder. Rename any game with the on-screen keyboard.
  Games on an unplugged drive are greyed out and come back when the drive does.
- **Art found for you:** covers, backgrounds and logos from Steam, the Microsoft Store and
  PCGamingWiki, plus SteamGridDB with a free key. A picker lets you choose among many
  versions for each game.
- **Any controller:** Xbox, PlayStation, Switch Pro and generic USB pads, hot-plugged. PC games
  get a virtual Xbox controller driven by your pad, so Xbox-only games accept any pad.
- **Controllers screen:** test every button, remap buttons (replace what a button does, or add
  a keyboard key to it), or remap the whole pad one button after another. A check catches a
  stick moved by accident. Choose which controller is player 1, 2 and so on, and see the
  battery level of wireless controllers there and on the home screen.
- **Screens:** choose the screen the launcher shows on and the screen games play on, or show
  the same picture on all screens. Games that insist on their own monitor are moved to the
  chosen one, and your screen layout is restored afterwards. If that screen is unplugged,
  everything goes to the main screen until it's back.
- **Sound:** a game's sound follows its screen (the TV's speakers for a game on the TV), or
  goes to an output you choose, such as a headset. Other apps keep their sound where it was.
- **Light:** about 0% CPU when idle; while a game runs the launcher stops drawing and frees
  its images.
- **Mouse too:** click, scroll and right-click to go back, for when the pad is out of reach.
- **In your language:** English or Spanish, switched in Settings without a restart; more can be
  added (see [Languages](#languages)).
- **Stays up to date:** checks once a day for a new version and offers it in Settings.

## Requirements

- Windows 10 or 11, 64-bit
- [ViGEmBus](https://github.com/nefarius/ViGEmBus/releases) for the virtual Xbox controller:
  built into JustPlay, which installs it when a game first needs it (optional: without it,
  games see your pad as it is)
- To build from source: [Rust](https://rustup.rs) (stable, MSVC toolchain) and the
  Windows 10/11 SDK (installed with the Visual Studio C++ build tools)

## Build from source

```powershell
git clone https://github.com/YvanTY/justplay-game-launcher.git
cd justplay-game-launcher
cargo build --release
.\target\release\game-launcher.exe
```

Without the Visual Studio C++ build tools (a multi-GB download), `.\build-gnu.ps1` builds
with Rust's GNU toolchain instead (`rustup toolchain install stable-x86_64-pc-windows-gnu`):
it runs the tests and writes `target\x86_64-pc-windows-gnu\release\game-launcher.exe`. That
exe has no icon; `.\tools\copy-exe-resources.ps1` copies it from a released `JustPlay.exe`.

With `packaging\redist\ViGEmBus_1.22.0_x64_x86_arm64.exe` present (the release script downloads
it), the build carries the driver installer; without it the launcher downloads it when needed.

SDL3 is included in `vendor/` and copied next to the executable by the build.
`.\packaging\build-release.ps1` builds both downloads into `dist\` (needs
[Inno Setup 6](https://jrsoftware.org/isinfo.php) for the installer). Without the Visual Studio tools:
`.\packaging\build-release.ps1 -Gnu -ResourcesFrom <a released JustPlay.exe>`.

## Setting up your games

Everything can be done from the launcher: quick panel > **Add games** for PC games,
**Emulators** for consoles. For anything else, JustPlay creates
`%APPDATA%\GameLauncher\config.toml` with commented examples on first start.

```toml
[[games]]
name = "God of War"
exe = 'E:\Games\God of War\GoW.exe'

[rpcs3]                       # PS3 games come from RPCS3's own list
exe = 'E:\Emulators\RPCS3\rpcs3.exe'

[[systems]]                   # any other emulator: ROMs found by extension
name = "Switch"
emulator = 'E:\Emulators\Ryujinx\Ryujinx.exe'
args = '--fullscreen "{rom}"'
roms = 'E:\Roms\Switch'
extensions = ["nsp", "xci"]

[art]                         # optional, for many more covers and backgrounds
steamgriddb_key = "your key"
```

## Languages

Each language is one file in `lang/`, such as `lang/es.toml`. To add one:

1. Copy `lang/es.toml` to `lang/<code>.toml` (`fr`, `pt-BR`...).
2. Set `name` to the language's own name and translate the right side of each line, keeping the
   `{placeholders}`.
3. Build: the language appears in Settings. `cargo test` lists any missing or unused text.

In the code, write new texts in English inside `tr!("...")` (Rust) or `Tr.t("...")` (Slint), then
add them to every file in `lang/`. A text with no translation shows in English.

## Controls

| Button | Action |
|---|---|
| D-pad / left stick | Move |
| A | Play / confirm |
| B | Back (on the game row: quit, after asking) |
| Y | Game options |
| LB / RB | Previous / next tab |
| LT / RT | Jump a page |
| Start | Quick panel (settings, controllers, add games, power) |
| Hold Start + Select (in a game) | Bring the launcher back |

Keyboard: arrows, Enter, Esc, Tab, Page Up / Page Down, F1. Mouse: click, wheel, right-click.

## Good to know

- Routing a game's sound to one output uses the same Windows feature as the volume mixer's
  per-app setting. Windows offers no official API for it, so a future Windows update could
  change it; the launcher logs what happens in `%APPDATA%\GameLauncher\launcher.log`.
- Games in exclusive full screen may not let themselves be moved to another screen;
  borderless and windowed games do.

## Built with

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

[Rust](https://www.rust-lang.org) · [Slint](https://slint.dev) (UI, under the Slint Royalty-free License) ·
[SDL3](https://libsdl.org) (controllers, zlib license) ·
[ViGEm](https://github.com/nefarius/ViGEmBus) (virtual Xbox controller) ·
[Symphonia](https://github.com/pdeljanov/Symphonia) (music)

## License

[MIT](LICENSE) © 2026 YvanTY
