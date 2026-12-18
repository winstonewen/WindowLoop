# WindowLoop (定序) GitHub 发布与涨 Star 资料包

> 本文件供你发布 GitHub 仓库、填写 Release Notes 与多平台宣发时直接复制使用。  
> 如你的实际 GitHub 用户名不是 `winstonwen`，推送前全局替换 `winstonwen` 即可。

---

## 1. GitHub 仓库基础配置（Settings → General / About）

- **Repository name**: `WindowLoop`
- **Description (About 一句话介绍，建议直接复制)**:
  > Ultra-fast (~485 KB) Liquid Glass Alt+Tab switcher for Windows 11 in pure Rust — with iOS-style window folders, pinning, fixed order & bilingual UI.
- **Topics（黄金标签组合，全部填入提升搜索曝光）**:
  `windows`, `windows-11`, `alt-tab`, `window-switcher`, `window-manager`, `rust`, `win32`, `productivity`, `portable`, `liquid-glass`
- **Social Preview 封面图**:
  - 在仓库页面进入 **Settings → General → Social preview → Edit → Upload an image**
  - 上传项目里的 `docs/assets/social-preview.png`（已严格按 `1280×640` 制作）
- **Releases 侧栏**: 启用 Releases、Issues、Discussions（可选）

---

## 2. 一键创建仓库与触发自动发版命令

完成 `gh auth login` 后，在项目根目录执行：

```powershell
# 1. 创建公开仓库并推送 main 分支
gh repo create WindowLoop --public --source=. --remote=origin --push `
  --description "Ultra-fast (~485 KB) Liquid Glass Alt+Tab switcher for Windows 11 in pure Rust — with iOS-style window folders, pinning, fixed order & bilingual UI."

# 2. 打 v0.2.0 标签并推送，自动触发 .github/workflows/release.yml 云端编译并发布 Release
git tag -a v0.2.0 -m "WindowLoop v0.2.0"
git push origin v0.2.0
```

> 推送标签后约 2 分钟，GitHub Actions 会自动在 **Releases** 页面生成 `WindowLoop.exe`、`WindowLoop-v0.2.0-x86_64-windows-portable.zip` 和 `SHA256SUMS.txt`。

---

## 3. GitHub Release Notes 模板（`v0.2.0`）

可直接编辑自动生成的 Release 描述为以下中英双语版：

```markdown
## WindowLoop v0.2.0 (定序)

Ultra-fast (~485 KB) Liquid Glass `Alt+Tab` switcher for Windows 11 written in pure Rust + Win32.

### Highlights
- **iOS/Android-Style Window Folders**: Drag any window card onto the center of another to group them; switch to a folder to summon all open members together.
- **Smart Folder Z-Order**: Normal windows automatically stay in front of maximized/fullscreen windows inside a folder, with full-desktop z-order linking so unrelated apps never interleave.
- **Pinning & Fixed Order**: Pin frequently used windows to fixed front slots; drag to card edges to reorder.
- **Windows 11 Adaptive Grid**: Automatically scales card sizes and columns based on system DPI and window count.
- **Auto Bilingual UI (EN / 简体中文)**: Follows Windows display language automatically (`lang=en` / `lang=zh` override supported in `WindowLoop.ini`).
- **<70ms Popup · ~485 KB Portable Single EXE**: Zero external dependencies, zero network access, no Windows services.

### Downloads
- **`WindowLoop.exe`** — Standalone portable executable (double-click to run)
- **`WindowLoop-v0.2.0-x86_64-windows-portable.zip`** — Portable archive with docs & license
- **`SHA256SUMS.txt`** — Checksums built reproducibly by GitHub Actions
```

---

## 4. 高 Star 首发宣发矩阵与文案模板

> **核心秘诀**：GitHub 拿高 Star 靠的是 **3 秒内看懂痛点 + 视觉冲击 + 硬核数据（485 KB / 纯 Rust / <70ms）**。如果能录一段 **10 秒 GIF/短视频** 展示「拖卡片合成文件夹 → 一键同时切出微信+IDE」，转发和 Star 率会直接翻倍！

### 4.1 Reddit (`r/windows`, `r/Windows11`, `r/rust`, `r/software`)

- **标题建议**:
  - `r/Windows11` / `r/windows`: `I built a ~485 KB Liquid Glass Alt+Tab switcher for Windows 11 in Rust — with iOS-style Window Folders and pinned fixed slots`
  - `r/rust`: `WindowLoop: A ~485 KB native Win32 Alt+Tab replacement in pure Rust (only windows-sys, <70ms popup, window folders)`
- **正文模板**:
  > I got tired of Windows `Alt+Tab` constantly shuffling my windows and needing two separate hops to bring up paired apps (like a maximized IDE + a floating chat/notes window).
  >
  > So I built **WindowLoop** — a single ~485 KB portable Rust + `windows-sys` binary with zero external dependencies:
  > - **Window Folders**: Hold `Alt`, drag one card onto the center of another to create a folder. Next time you switch to it, all open windows in the group come forward together — with normal windows stacked neatly in front of maximized/fullscreen ones.
  > - **Fixed Pin Slots**: Pin windows to predictable positions so muscle memory actually works.
  > - **Liquid Glass UI + DWM Live Thumbnails**: Opens in `<70 ms`, redraws in `~6 ms`, automatically adapts grid size to DPI and window count.
  > - **Offline & Minimal**: Zero telemetry, no installer, no Windows services, auto English/Chinese UI, MIT licensed, CI-built releases with SHA256.
  >
  > GitHub: https://github.com/winstonwen/WindowLoop
  >
  > Would love feedback on edge cases (multi-monitor setups, always-on-top apps, or games)!

### 4.2 Hacker News (`Show HN`)

- **标题**: `Show HN: WindowLoop – A 485 KB Rust Alt+Tab switcher for Windows with window folders`
- **首条作者评论**:
  > Hi HN! I wrote WindowLoop because Windows' built-in Alt+Tab breaks muscle memory by reshuffling MRU order and doesn't let you group paired windows (e.g., a maximized editor + a floating terminal/chat) into a single switch target.
  >
  > Technical notes that might be interesting:
  > - Pure Rust + `windows-sys` only (~485 KB stripped LTO binary, no Electron/WebView/WinUI runtime).
  > - Uses a low-level keyboard hook (`WH_KEYBOARD_LL`), DWM thumbnails, layered window (`UpdateLayeredWindow`) with cached liquid-glass rendering (`<70ms` cold popup, `~6ms` warm frame).
  > - When restoring a folder, WindowLoop orders normal windows ahead of maximized/fullscreen windows and explicitly chains z-order behind the lead window via `SetWindowPos`, then re-checks against the full desktop z-order so slow-restoring or unrelated maximized apps don't interleave.
  >
  > MIT licensed, portable, and offline. Happy to answer questions or hear feedback!

### 4.3 V2EX（`/go/share` 分享创造）

- **标题**: `用纯 Rust 写了一个 485 KB 的 Windows 11 液态玻璃 Alt+Tab 切换器「定序」：支持像手机桌面一样把窗口拖进文件夹，一键整组切出`
- **正文模板**:
  > Windows 自带的 Alt+Tab 有两个一直让我难受的点：
  > 1. 每次切换都会打乱顺序，常用窗口找不到固定位置；
  > 2. 经常需要同时看两个搭配的软件（比如全屏/最大化的 IDE + 悬浮的微信或笔记），每次都要切两遍，切完还常被别的软件夹在中间挡住。
  >
  > 所以用纯 Rust + `windows-sys` 写了一个开源小工具 **定序（WindowLoop）**，单文件仅 **~485 KB**，零外部依赖、不装系统服务、完全离线：
  > - **手机桌面手势合并窗口文件夹**：按住 Alt，把一张卡片拖到另一张中央就合并成文件夹；下次切到文件夹，组内窗口一起弹出，并且自动把普通小窗口放到全屏/最大化窗口前面，第三方窗口不会插队。
  > - **固定位置不乱序**：右键固定常用窗口，边缘拖拽自由排序。
  > - **液态玻璃 UI + DWM 实时缩略图**：弹出耗时 `<70ms`，连续重绘 `~6ms`，按系统 DPI 和窗口数自适应卡片大小。
  > - **极简托盘 + 自动中英双语**：托盘只留「功能开关 / 开机自启 / 退出」三项，GitHub Actions 云端自动编译发版并附 SHA256。
  >
  > 项目地址：https://github.com/winstonwen/WindowLoop  
  > MIT 协议开源，欢迎试用提建议，顺手点个 Star 就更好了！

### 4.4 少数派 / 知乎 / 小红书 / 酷安（图文或 15 秒演示视频）

- **黄金钩子标题**:
  - 《受够了 Windows 的 Alt+Tab，我用 Rust 写了个 485KB 的液态玻璃替代品，还能像 iPhone 一样建窗口文件夹》
- **最佳内容结构（3 张图 / 15 秒录屏）**:
  1. 0–3s：痛点演示（原生 Alt+Tab 乱序 + 切出微信把背后的工作软件挡没了）
  2. 4–10s：高光操作（按住 Alt 把两张卡片拖到中央合成文件夹 → 从其他全屏软件一键切回，小窗稳稳浮在大窗前）
  3. 11–15s：硬核背书（485KB 单文件、Rust 开源 MIT、完全离线、GitHub 免费下载）

---

## 5. 发布前 60 秒自检清单

- [ ] 确认实际 GitHub 用户名（若非 `winstonwen`，批量替换 `Cargo.toml`、`README.md`、`README.zh-CN.md`、`LICENSE` 及封面图底栏链接）
- [ ] 在 GitHub 仓库 Settings 上传 `docs/assets/social-preview.png`
- [ ] 填好仓库 About 描述与 10 个 Topics 标签
- [ ] 推送 `v0.2.0` 标签，确认 Actions 的 CI 与 Release 均变绿，下载一遍 Release 里的 `WindowLoop.exe` 实测
- [ ] （强烈加分）实机录一段 8～12 秒的 GIF 放到 README 顶部，让点进仓库的人不用看字 3 秒就想点 Star
