<div align="center">

# BetterMixer

**A wider volume range inside the Windows 11 volume mixer. Set any app from 0.01% to 300%.**

[![Latest release](https://img.shields.io/github/v/release/DiogoSalvador09/bettermixer?style=flat-square&color=111111&label=release)](https://github.com/DiogoSalvador09/bettermixer/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-111111?style=flat-square)](LICENSE)
[![Platform: Windows 11 23H2](https://img.shields.io/badge/platform-Windows%2011%2023H2-111111?style=flat-square)](#requirements)
[![Built with Rust and C++](https://img.shields.io/badge/built%20with-Rust%20%2B%20C%2B%2B-111111?style=flat-square&logo=rust&logoColor=white)](#how-it-works)
[![Status: early](https://img.shields.io/badge/status-early-111111?style=flat-square)](#status)

<br>

<img src="docs/mixer.png" width="720" alt="The Windows volume mixer with BetterMixer sliders, from Discord at 0.3% to Netflix at 250%">

<sub>The real mixer. Silent sample apps stand in for the ones shown.</sub>

</div>

<br>

Some apps are too quiet even at 100%. Others are too loud at 1%, and the next step down is silence. BetterMixer replaces the sliders in the mixer you already use with ones that cover both ends.

There is no extra window. Press <kbd>Win</kbd> + <kbd>Ctrl</kbd> + <kbd>V</kbd> and the sliders are there.

## Contents

- [Status](#status)
- [Features](#features)
- [Requirements](#requirements)
- [Install](#install)
- [Usage](#usage)
- [How it works](#how-it-works)
- [Resource use](#resource-use)
- [Privacy and safety](#privacy-and-safety)
- [Known limits](#known-limits)
- [Development](#development)
- [Uninstall](#uninstall)
- [Built with](#built-with)
- [License](#license)

## Status

This is an early version, tested on one PC.

- [x] 0.01% to 100% for every app and for the main volume
- [x] Boost apps up to 300%, with a limiter
- [x] Download, and start with Windows
- [ ] Boost tested on a range of real apps. So far it is measured with a test tone.
- [ ] Windows 11 24H2 and later

## Features

| | |
|---|---|
| **Above 100%** | Boosts an app up to 300%. A limiter keeps loud moments from clipping. |
| **No nasty surprises** | Sliders stop at 100% and need a clear extra push to go on. One move adds at most 25%. |
| **Below 1%** | The first part of every slider covers 0.01% to 1%, with a small mark at 1%. |
| **Per app and whole PC** | Works on each app and on the main volume. |
| **In both places** | The mixer under <kbd>Win</kbd> + <kbd>Ctrl</kbd> + <kbd>V</kbd>, and **System > Sound > Volume mixer** in Settings. |
| **Type a number** | Click the percentage and enter a value such as `0.3`. |
| **Fine steps** | The arrow keys move in small steps that get finer as you go lower. The mouse wheel does the same on the main volume. |
| **Remembers each app** | An app gets its level back when it opens again. |
| **Always on** | Starts with Windows, so your levels and boosts are always there. |
| **Processes only what it must** | At 100% or below it only sets Windows' own volume. A boosted app's number turns red. |
| **Light** | About 7 MB of memory and close to no CPU while idle. See [Resource use](#resource-use). |

## Requirements

- Windows 11 23H2, 64-bit. This is the only version tested. 24H2 moved the mixer to another process and is not supported yet.
- To build it yourself: [Rust](https://rustup.rs) 1.88 or later, and [Visual Studio Build Tools 2022](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022) with **Desktop development with C++**.

## Install

1. Download [bettermixer-windows-x64.zip](https://github.com/DiogoSalvador09/bettermixer/releases/latest/download/bettermixer-windows-x64.zip).
2. Extract the whole zip to a folder you will keep.
3. Open `bettermixer.exe`.

BetterMixer starts with Windows from then on. No administrator rights are needed.

The program isn't signed, so Windows may say it protected your PC. Choose **More info**, then **Run anyway**, or build it from source instead.

**Update:** turn BetterMixer off, sign out and back in, and replace the files.

**Build from source**

```bat
git clone https://github.com/DiogoSalvador09/bettermixer
cd bettermixer
build.cmd
build\bettermixer.exe
```

## Usage

| To do this | Do this |
|---|---|
| Open the mixer | <kbd>Win</kbd> + <kbd>Ctrl</kbd> + <kbd>V</kbd>, then scroll to **BetterMixer** |
| Change the main volume | <kbd>Win</kbd> + <kbd>A</kbd> |
| Enter an exact level | Click the percentage, type, press <kbd>Enter</kbd>. <kbd>Esc</kbd> cancels. |
| Move in small steps | Arrow keys when a slider is selected, or the mouse wheel over the main volume |

<div align="center">
<img src="docs/type.png" width="720" alt="Typing 0.3 as the volume of an app">
</div>

| Range | Step |
|---|---|
| 0.01% to 0.1% | 0.01% |
| 0.1% to 1% | 0.05% |
| 1% to 100% | 1% |
| 100% to 300% | 5% |

To turn it off, open `bettermixer.exe` again and choose **Yes**. The normal Windows sliders come back.

## How it works

Windows accepts app volumes far below 1%. Its own slider just doesn't offer them. BetterMixer has two parts:

- **The add-on** (`addon/`, C++) runs inside the Windows panel that shows the mixer, and inside the Settings app. It hides each Windows slider and puts its own in the same place. It is loaded with `InitializeXamlDiagnosticsEx`, the Windows API that XAML debugging tools use.
- **The background app** (`src/`, Rust) sets the volumes, remembers them, and loads the add-on again whenever the panel restarts. The panel itself isn't allowed to control audio, so the add-on asks the background app over a local pipe.

Windows refuses app volumes above 100%. To boost an app, the background app turns it down to 1%, captures that app's sound with [process loopback](https://learn.microsoft.com/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_process_loopback_params), amplifies it and plays it on the same output. The captured sound is never stored.

A crash must not leave a boosted app at 1%, so:

- The old level is written to disk before an app is turned down.
- A second small process puts it back if the background app dies.
- If an app changes its own volume while boosted, the boost ends before the louder sound comes through.
- If Windows returns silence, as it may for protected video, the boost is undone.

If the background app stops, or a row can't be matched to an app with certainty, that row goes back to the normal Windows slider.

## Resource use

Measured on one Windows 11 23H2 PC with seven apps in the mixer. CPU is a share of one core.

| | |
|---|---|
| **CPU, idle** | 0.2% or less |
| **CPU, dragging a slider** | About 1% |
| **CPU, boosting an app** | About 0.7% |
| **Memory, background app** | About 7 MB private, including the small process that undoes a boost after a crash |
| **Memory added to the Windows panel** | About 4 MB. It did not build up over repeated opens. |
| **Time to apply a change** | 0.3 ms typical, under 1 ms for 95% of changes |
| **Disk** | Under 1 MB for the program. Levels are saved once when a drag pauses. |
| **Network** | None |
| **Added audio delay** | None at 100% or below. 42 to 53 ms while boosting. |

## Privacy and safety

- It makes no network connections and collects nothing.
- Your levels are kept in `%LOCALAPPDATA%\BetterMixer\levels.json`.
- Only your Windows account and the Windows panel can connect to the pipe.
- Nothing is loaded into the apps you listen to, and no driver is installed.
- It does load code into a Windows shell process and the Settings app, using an API meant for debugging. Antivirus or anti-cheat software may object to that.

## Known limits

- A Windows update can change the mixer and stop the sliders from appearing until this project is updated.
- How low the main volume really goes depends on the sound device. One device used in testing barely got quieter below 0.5%. App sliders don't have this limit.
- A boosted app plays about 50 ms late. You are unlikely to notice it in videos, but avoid boosting a fast-paced game.
- Boosted sound had two breaks of 5 to 10 ms in about six minutes of testing. The cause isn't known yet.
- Extremely quiet moments may drop out while an app is boosted, because Windows can turn them into silence.
- System sounds and the main volume can't be boosted.
- If a boosted app is opened while BetterMixer isn't running, it can start at 1%. Start BetterMixer, or raise the app in the mixer.
- Recording software that captures a boosted app directly gets the turned-down sound.
- In Settings, an app that plays on two outputs has two rows. Both show and change the same level.

## Development

| Command | What it does |
|---|---|
| `build.cmd` | Runs the slider scale tests and builds everything into `build\` |
| `build.cmd zip` | The same, and packs the zip for a release |
| `cargo test` | Tests app matching, saved levels and the limiter |
| `boosttest` | Tests boosting end to end with a tone people can't hear. Close BetterMixer first, then run `target\release\boosttest.exe`. |
| `perf-test.ps1` | Measures the background app's CPU use and speed. Needs `bettermixer` running and about 30 seconds. |
| `build.cmd log`, then `dev-test.ps1` | Opens the real mixer and lets the add-on test its own controls on a silent test app |

Stop `bettermixer` and restart `ShellExperienceHost` before rebuilding, because Windows keeps the add-on's file in use.

Bug reports are welcome. Please include your Windows version from `winver`.

## Uninstall

1. Set boosted and turned-down apps to 100% in the mixer. Windows keeps the last level by itself.
2. Open `bettermixer.exe` again and choose **Yes** to turn it off, then sign out and back in.
3. Delete its folder and `%LOCALAPPDATA%\BetterMixer`.

## Built with

**Libraries**

- [windows-rs](https://github.com/microsoft/windows-rs): Windows APIs from Rust
- [serde_json](https://github.com/serde-rs/json): reading and writing the saved levels
- [C++/WinRT](https://github.com/microsoft/cppwinrt): the add-on's sliders

**Windows features**

- [Core Audio session API](https://learn.microsoft.com/windows/win32/coreaudio/core-audio-apis-in-windows-vista): app and main volume
- [XAML Diagnostics](https://learn.microsoft.com/windows/win32/api/xamlom/nf-xamlom-initializexamldiagnosticsex): loading the add-on into the mixer

**Projects that showed the way**

No code was copied from these.

- [Windows 11 Notification Center Styler](https://github.com/ramensoftware/windhawk-mods/blob/main/mods/windows-11-notification-center-styler.wh.cpp) by m417z: showed that XAML Diagnostics works in this panel
- [Refined Quick Settings and Sound](https://github.com/HeyOkay/Refined-Quick-Settings-and-Sound) by HeyOkay: a Windhawk mod that reworks the same panel on 24H2
- [EarTrumpet](https://github.com/File-New-Project/EarTrumpet): the well-known volume mixer for Windows

## License

[MIT](LICENSE). Not made by or affiliated with Microsoft.
