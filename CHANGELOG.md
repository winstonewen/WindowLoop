# Changelog

All notable changes to **WindowLoop (定序)** are documented in this file.

## [0.2.0] - 2026-12-18

### Added
- **Bilingual UI (English & Simplified Chinese)**: Automatically follows your Windows UI language (`GetUserDefaultUILanguage`), with optional `lang=en` / `lang=zh` override in `WindowLoop.ini`.
- **iOS/Android-style Window Folders**: Drag a window card onto the center of another card to create a folder, or onto an existing folder to join; switching to a folder restores and brings all open members forward together.
- **Smart Folder Z-Order Stacking**: Normal windows are automatically placed in front of maximized or fullscreen windows within a folder, with full-desktop z-order linking so unrelated apps never interleave between group members.
- **Windows 11 Adaptive Grid Layout**: Automatically scales card sizes and columns based on system DPI, monitor work area, and open window count (up to 7 columns per row).
- **Minimal Tray Menu**: Streamlined right-click tray menu with **Features** (`Window Folders`, `Liquid Glass`), **Launch at Startup**, and **Quit WindowLoop**.

### Improved
- **~93% Faster Popup Latency**: Paint cache, blur pipeline, and `opt-level = 3` cut panel popup time from ~750ms down to `<70ms` and warm redraws to `~6ms`.
- **Reliable Startup & Resume**: Automatic tray registration retry on boot (`TaskbarCreated`) and `--resume` startup mode with normal process priority restoration.

## [0.1.0] - 2026-12-16

### Added
- Initial standalone Rust + `windows-sys` release with Liquid Glass UI, DWM live thumbnails, window pinning, drag-to-reorder, primary monitor centering, and portable configuration.
