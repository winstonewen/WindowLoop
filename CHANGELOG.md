# Changelog

All notable changes to **WindowLoop (定序)** are documented in this file.

## [0.2.4] - 2027-01-01

### Added & Improved
- **Instant Right-Click & Liquid Glass UI Overhaul**:
  - Added persistent thread-local GDI `Surface` pools (panel, menu, text), `HFONT` cache, and downsampled menu backdrop cache—eliminating per-frame and per-string GDI allocations and synchronous `GdiFlush()` overhead.
  - Eliminated redundant full-panel redraws when opening card context menus, added `WM_MOUSELEAVE` hover cleanup, and deferred disk persistence until panel dismissal so clicking menu actions responds instantaneously.
  - Refined Liquid Glass styling across the context menu (translucent frosted surface, sky-blue / rose hover pills, frosted dividers, crisp vector icons), card hover/selection highlights, folder pin capsules and 2×2 mini-tiles, plus a header mode badge (`固定次序` / `最近使用`).
- **Pinned Anchor Priority & Always-Visible Pin Action**:
  - In fixed-order mode, pressing `Alt+Tab` now prioritizes pinned anchor slots when present (1st pinned → 2nd pinned, falling back to your previously used app when no other pinned anchor applies).
  - Card right-click menus now always show **Pin here / Unpin**; clicking **Pin here** while in **Sort by Recently Used** mode automatically exits recent-sorting mode and pins the target card (or entire folder).

### Fixed (Red-Team Security & Reliability Audit)
- **Mixed-Pin Folder Semantics**: Upgraded `Action::Pin(usize, bool)` with explicit target pin state and `Order::set_pin()`, preventing mixed-state folders from accidentally unpinning when clicking **Pin here**.
- **Independent Deferred Persistence Tracking**: Separately tracks `order` and `ini` dirty/failure states so a successful order write never masks an `ini` write failure; notifies once on panel dismissal and retries persistence on exit.
- **Zero-Leak GDI Failure Handling**: Validates every GDI creation step with full rollback, never caches null `HFONT` handles, checks `UpdateLayeredWindow` return status, and rolls back context-menu state if menu rendering fails.
- **Non-Destructive Recent-Order View**: **Sort by Recently Used** mode now uses an in-memory transient `recent_order` view without mutating saved fixed `slots` or writing to disk on focus changes, preserving exact pinned slot order when toggled off.
- **Atomic Watchdog & Hook Recovery**: Uses atomic `HELD.compare_exchange` to prevent `Esc` + rapid `Alt`-release race commits, and retains an 80ms recovery watchdog when `GetAsyncKeyState` is blocked.
- **Safe Single-Instance Update Handover**: Only the primary mutex-holding instance cleans staged `.new`/`.old` files; validates staged binaries before swap and keeps the running instance alive if applying an update fails.
- **Layered Folder Z-Order & Modal Dialog Mapping**: Chains topmost and non-topmost folder members within separate z-bands and maps foreground modal dialogs back to their owning folder member.
- **Strict Cleanliness**: Zero warnings under `RUSTFLAGS="-D warnings"` and `clippy::all`, full `rustfmt` compliance, and 49 passing unit tests.

## [0.2.3] - 2027-01-01

### Fixed & Changed
- **True Fixed Order by Default (Closes #1)**: In the default fixed-order mode (**Sort by Recently Used** / `按最近使用排序` off), **neither pinned nor unpinned windows or folders automatically reorder when switching**. Every card stays locked in its exact position so you keep spatial muscle memory, while pressing `Alt+Tab` moves the selection highlight directly to your previously used app for instant one-tap toggling.
- **Clear Two-Mode Separation**:
  - **Fixed Order (Default)**: All cards stay completely motionless on switch; **Pin here** keeps favorite apps in the front group and remembers their slots across restarts.
  - **Sort by Recently Used (`按最近使用排序`)**: Sorts all windows and folders globally by recency (slot #1 = active, slot #2 = previous, `Alt+Tab` highlights slot #2); turning it off immediately restores all pinned slots intact.
- **Updated Documentation & Tests**: Clarified fixed-order vs. recent-order behavior in `README.md` and `README.zh-CN.md`, and replaced legacy unpinned-promotion tests with `fixed_order_never_reorders_pinned_or_unpinned_on_switch`.

## [0.2.2] - 2027-01-01

### Added
- **Built-In Silent GitHub Auto-Updater (Zero External Dependencies)**:
  - Uses native Windows **WinHTTP** (automatically inherits system proxy settings) to check `winstonewen/WindowLoop` GitHub Releases and compare semantic versions.
  - Downloads `WindowLoop.exe` and `SHA256SUMS.txt` and verifies both the PE `MZ` header and exact **SHA-256** digest via Windows **BCrypt** before touching the local binary.
  - Performs an atomic, console-free in-place swap (`WindowLoop.exe` → `.old`, staged `.new` → `WindowLoop.exe`) only when idle (never interrupts an active `Alt+Tab` switch or tray menu), releases the single-instance mutex cleanly, relaunches with `--wait-pid`, and cleans up `.old` on startup while preserving `WindowLoop.ini` and `WindowLoop.order`.
  - Added **Auto-Update** (`自动检查更新`, `auto_update` in `WindowLoop.ini`, enabled by default: checks 15s after launch and every 6 hours) in tray **Features**, plus a manual **Check for Updates** (`检查更新`) item in the tray menu.

### Changed & Improved
- **Global MRU Ordering & Instant One-Tap Switching**:
  - Upgraded the tray toggle to **Sort by Recently Used** (`按最近使用排序`, reusing `pin_mru` in `WindowLoop.ini`). When enabled, all windows and folders sort globally by recency—slot #1 is always your active window/folder, slot #2 is always your previous window/folder, and pressing `Alt+Tab` immediately highlights slot #2 so one tap toggles cleanly between your two most recent apps. Turning it off restores all previously pinned slots intact.
  - Added a live recency history stack (`recent`, seeded from Windows Z-order on startup) and `first_mru()` initial selection so pressing `Alt+Tab` never pre-selects the currently running window when 2+ windows are open.
  - Automatically hides the inactive **Pin here / Unpin** card context menu entry while global **Sort by Recently Used** mode is active.

### Fixed
- **Prevent Plain `Tab` False-Triggering**: Explicitly tracks left/right `Alt` key state (`LALT_DOWN` / `RALT_DOWN`) inside `WH_KEYBOARD_LL`, requires `WM_SYSKEYDOWN` + `LLKHF_ALTDOWN` + observed `Alt` down to open the switcher, and self-heals stale `Alt` state on any non-Alt key without `LLKHF_ALTDOWN`. Fixes plain `Tab` accidentally summoning WindowLoop under elevated hooks (such as PowerToys) or anti-keylogger drivers.
- **Reliable Foreground Window Detection**: Expanded `resolve_current()` matching (`fg` → `GA_ROOTOWNER` → `GA_ROOT` → same-PID window match → visible non-minimized `last_foreground` fallback) so owned dialogs, UWP/child windows, floating popups, or taskbar/IME focus no longer cause `Alt+Tab` to pre-select the currently active app.
- **Consistent Folder Pin State**: Unifies pin flags for members of the same folder on load and when joining a folder, preventing a single application from splitting across pinned and unpinned slots in `WindowLoop.order`.

## [0.2.1] - 2026-12-27

### Added
- **Optional Pinned MRU Sorting**: New tray toggle **Auto-Sort Pinned by Recent** (`固定窗口按最近使用排序`, `pin_mru` in `WindowLoop.ini`, off by default) lets pinned windows and pinned folders reorder among themselves by recency while staying ahead of unpinned windows.
- **Graceful CLI Exit & Build Script Restart**: Added `WindowLoop.exe --quit` to cleanly close a running instance via `WM_CLOSE`, and `-Restart` in `build.ps1`.

### Fixed & Improved
- **Small-on-Top Folder Z-Order**: Inside window folders, non-maximized windows now automatically stack from smaller to larger ahead of maximized or fullscreen windows so larger windows never cover smaller ones.
- **Reliable Foreground Handoff**: Added safe `AttachThreadInput` + `BringWindowToTop` + `SwitchToThisWindow` fallback so switching from browsers under strict `ForegroundLockTimeout` reliably raises Qt5/third-party apps (such as WeChat) on the first try.
- **Security Driver Compatibility**: Automatically falls back to `WH_KEYBOARD_LL` hook state when anti-keylogger drivers zero out `GetAsyncKeyState`, preventing premature window switching while holding `Alt+Tab`.
- **Silent Single-Instance**: Launching a second copy while WindowLoop is already running now exits silently without showing a popup dialog.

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
