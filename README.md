<div align="center">

# WindowLoop (定序)

**Ultra-fast Liquid Glass `Alt+Tab` switcher for Windows 11 — with iOS-style window folders, pinning, and predictable ordering.**

**English** · [简体中文](README.zh-CN.md)

[![Release](https://img.shields.io/github/v/release/winstonewen/WindowLoop?style=flat-square&color=1570f0)](https://github.com/winstonewen/WindowLoop/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/winstonewen/WindowLoop/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/winstonewen/WindowLoop/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Windows%2011%20%2F%2010-x64-0078D6?style=flat-square&logo=windows)](https://github.com/winstonewen/WindowLoop/releases/latest)
[![Binary Size](https://img.shields.io/badge/Portable%20Single%20EXE-~485%20KB-2ea44f?style=flat-square)](https://github.com/winstonewen/WindowLoop/releases/latest)
[![Rust](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Win32-dea584?style=flat-square&logo=rust)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)

[**Download Portable Release**](https://github.com/winstonewen/WindowLoop/releases/latest) · [**Features**](#-features) · [**Window Folders**](#-window-folders) · [**Shortcuts**](#-shortcuts--gestures) · [**Build from Source**](#-build-from-source)

<br />

<img src="docs/assets/preview-main-en.png" alt="WindowLoop Liquid Glass Alt+Tab Switcher" width="880" />

</div>

---

## Why WindowLoop?

Windows' built-in `Alt+Tab` constantly shuffles your windows based on recency. Every time you switch between an IDE, browser, notes, and chat, your muscle memory breaks—and switching to a workspace of two paired windows always takes multiple hops.

**WindowLoop** is a native **~485 KB** Rust + Win32 portable replacement that gives you **predictable window slots**, **one-step Window Folders**, and a crisp **Liquid Glass** interface that opens in **<70 ms** with zero external dependencies.

| Capability | Windows Built-in `Alt+Tab` | **WindowLoop** |
| :--- | :---: | :---: |
| **Pin windows to fixed slots** | No | **Yes** (never shuffled, muscle-memory friendly) |
| **Group windows into folders (iOS/Android gesture)** | No | **Yes** (drag to center to merge, activate all at once) |
| **Smart z-order stacking inside folders** | No | **Yes** (normal windows float cleanly above maximized ones) |
| **Drag-and-drop manual reordering** | No | **Yes** (drag to card edges) |
| **Adaptive DPI grid + live DWM thumbnails** | Basic | **Yes** (auto-scales smoothly with window count & DPI) |
| **Single portable `.exe`, zero install & zero network** | — | **~485 KB**, pure Rust + `windows-sys` |
| **Auto Bilingual UI (English & Simplified Chinese)** | System | **Yes** (follows OS language, optional `.ini` override) |

---

## ✨ Features

- **Liquid Glass UI & DWM Live Thumbnails**: Translucent frosted backdrop with specular highlights, smooth shadows, and real-time DWM window previews—plus a toggle in the tray to switch off blur whenever you prefer.
- **Instant Performance**: Optimized render cache and native Win32 pipeline (`<70 ms` popup latency, `~6 ms` warm redraws, zero Electron/WebView overhead).
- **True Fixed Ordering & Optional MRU Mode**:
  - **Fixed Order (Default)**: All windows and folders—both pinned and unpinned—stay strictly locked in place when you switch between them. Pressing `Alt+Tab` never shuffles cards; when pinned slots exist, the initial highlight prioritizes your pinned anchors (jumping to the 1st pinned app, or the 2nd pinned app if you are already on the 1st, and falling back to your previously used app when no other pinned anchor applies).
  - Right-click any card to **Pin here** or **Unpin** so favorite windows stay in the front pinned group and remember their slots across restarts; drag cards to the **edge** of another card to reorder within the same group.
  - Prefer native recency ordering? Enable **Sort by Recently Used** in tray **Features** to sort all windows and folders globally by recency (active app at slot #1, previous app at slot #2, highlighted by default on `Alt+Tab`). Turning it off immediately restores your fixed pinned slots intact.
- **Windows 11 Adaptive Grid**: Automatically adjusts card scale and grid dimensions to your system DPI, monitor work area, and window count—larger, crisper cards when fewer windows are open, smoothly compacting as you open more (up to 7 columns per row with `Page Up` / `Page Down` and mouse-wheel paging).
- **Minimal Tray Footprint & Auto-Update**: Clean right-click menu with **Features** (`Window Folders`, `Liquid Glass`, `Sort by Recently Used`, `Auto-Update`), **Launch at Startup**, **Check for Updates**, and **Quit WindowLoop**. Built-in GitHub updater uses Windows WinHTTP + SHA-256 verification to silently replace and restart with zero external dependencies. Exits cleanly and immediately restores Windows' default `Alt+Tab`.

---

## 📁 Window Folders

Group related windows (for example, your **IDE + Chat** or **Browser + Notes**) into a single card and summon them together in one `Alt+Tab`:

<div align="center">
  <img src="docs/assets/preview-folder-en.png" alt="WindowLoop Window Folders" width="840" />
</div>

- **Drag to Center to Merge**: While holding `Alt`, drag one window card onto the **center** of another card until you see **New Folder**, then release.
- **Drag to Join**: Drag another window onto the center of an existing folder to add it.
- **One-Step Group Summon**: Select the folder and release `Alt` (or click it) to restore and raise all open windows in that folder together.
- **Smart Z-Order Stacking**: Inside a folder, **smaller windows** are automatically placed in front of **larger, maximized, or fullscreen windows**, and group members are linked back-to-back so unrelated background apps never slip in between.
- **Non-Destructive Management**: Right-click a folder card to **Remove** individual members or **Ungroup Folder** without closing any window.

---

## ⌨️ Shortcuts & Gestures

| Action | Behavior |
| :--- | :--- |
| `Alt + Tab` / `Alt + Shift + Tab` | Open switcher and cycle forward / backward; release `Alt` to switch |
| `Arrow Keys` / `Page Up` / `Page Down` / Mouse Wheel | Navigate grid or flip pages while holding `Alt` |
| `Esc` | Cancel without switching |
| `Ctrl + Alt + Tab` | Passed through to Windows untouched |
| **Click** a card | Switch immediately |
| **Click `×`** on a window card | Close that window (hidden on folders to prevent accidental bulk close) |
| **Drag to card edge** | Reorder cards within the same pin state |
| **Drag to card center** | Create a **New Folder** or **Add to Folder** |
| **Right-click a card** | Pin / Unpin, New Folder, Add to Folder, Remove member, or Ungroup Folder |

---

## 🚀 Quick Start

1. Download **`WindowLoop.exe`** (or the portable `.zip`) from [**GitHub Releases**](https://github.com/winstonewen/WindowLoop/releases/latest).
2. Double-click `WindowLoop.exe` — a blue dual-window icon appears in your system tray.
3. Press `Alt + Tab` right away.
4. *(Optional)* Right-click the tray icon and enable **Launch at Startup** (writes a standard `HKCU\...\Run` entry for the current user only).

> **Note on Windows SmartScreen**: Because WindowLoop is an independent open-source binary without a paid code-signing certificate, Windows SmartScreen may show a prompt on first launch. Every release is built transparently by [GitHub Actions](.github/workflows/release.yml) with published `SHA256SUMS.txt`—or you can compile it from source in seconds.

---

## 🌐 Language & Portable Config

WindowLoop stores all state right next to `WindowLoop.exe` so your setup moves with the folder:

- **`WindowLoop.ini`**: Stores feature toggles (`folders`, `glass`, `pin_mru`, `auto_update`) and optional language override.
  - By default, WindowLoop automatically follows your Windows display language (Chinese UI on Chinese Windows, English UI everywhere else).
  - To force a specific language, add `lang=en` or `lang=zh` to `WindowLoop.ini`:
    ```ini
    [features]
    folders=1
    glass=1
    lang=en
    ```
- **`WindowLoop.order`**: Stores executable paths, pin states, and folder groupings. **Never stores window titles, keystrokes, or thumbnails.**

---

## 🔒 Privacy & Security

- **100% Offline**: Zero network calls, zero telemetry, zero update checkers.
- **No Admin Rights or Services**: Runs strictly as a standard user process; exiting restores default Windows `Alt+Tab` immediately.
- **Minimal Dependency Surface**: Only a single crate dependency (`windows-sys`) calling standard Win32 APIs.

---

## 🛠️ Build from Source

Requirements: Windows 11/10 (x64) and [Rust](https://rustup.rs/) (`rust-toolchain.toml` selects `stable-x86_64-pc-windows-gnu` automatically).

```powershell
# Run unit tests and build release\WindowLoop.exe
.\build.ps1

# Run tests, release build, and offscreen --verify check
.\build.ps1 -Verify
```

Or with Cargo directly:

```powershell
cargo test --locked
cargo build --release --locked
```

---

## 📄 License

Licensed under the [MIT License](LICENSE).

<div align="center">
  <sub>If WindowLoop makes your Windows workflow faster, consider giving it a ⭐ on GitHub!</sub>
</div>
