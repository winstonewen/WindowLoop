<div align="center">

# 定序（WindowLoop）

**Windows 11 极速液态玻璃 `Alt+Tab` 窗口切换器 — 支持 iOS 风格窗口文件夹、固定位置不乱序与自适应布局。**

[English](README.md) · **简体中文**

[![Release](https://img.shields.io/github/v/release/winstonewen/WindowLoop?style=flat-square&color=1570f0)](https://github.com/winstonewen/WindowLoop/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/winstonewen/WindowLoop/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/winstonewen/WindowLoop/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Windows%2011%20%2F%2010-x64-0078D6?style=flat-square&logo=windows)](https://github.com/winstonewen/WindowLoop/releases/latest)
[![Binary Size](https://img.shields.io/badge/单文件便携版-~485%20KB-2ea44f?style=flat-square)](https://github.com/winstonewen/WindowLoop/releases/latest)
[![Rust](https://img.shields.io/badge/Rust%20%2B%20Win32-零依赖-dea584?style=flat-square&logo=rust)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)

[**下载最新便携版**](https://github.com/winstonewen/WindowLoop/releases/latest) · [**核心功能**](#-核心功能) · [**窗口文件夹**](#-窗口文件夹) · [**快捷键与手势**](#-快捷键与手势) · [**从源码编译**](#-从源码编译)

<br />

<img src="docs/assets/preview-main-zh.png" alt="定序（WindowLoop）液态玻璃窗口切换器" width="880" />

</div>

---

## 为什么做「定序」？

Windows 自带的 `Alt+Tab` 每次切换都会打乱窗口顺序，开五六个软件时很难形成肌肉记忆；而且当你想同时切出一组搭配使用的软件（例如**最大化的编辑器 + 悬浮的微信/文档**），往往要连切两次，还容易被其他后台软件插队挡住。

**定序（WindowLoop）** 使用纯 Rust + Win32 原生编写，单文件仅约 **485 KB**，弹出延迟 **<70 毫秒**，让你在 Windows 上同时拥有**固定不乱序的窗口位**、**手机桌面般的窗口文件夹**与**液态玻璃视觉体验**。

| 能力对比 | Windows 原生 `Alt+Tab` | **定序（WindowLoop）** |
| :--- | :---: | :---: |
| **固定窗口到专属位置** | 不支持 | **支持**（固定位永不打乱，形成肌肉记忆） |
| **窗口文件夹（手机桌面合并手势）** | 不支持 | **支持**（拖到中央合并，一次切出整组窗口） |
| **组内智能层级防遮挡** | 不支持 | **支持**（普通窗口自动浮在全屏/最大化窗口前，第三方窗口不插队） |
| **拖拽自由排序** | 不支持 | **支持**（拖到卡片边缘排序） |
| **自适应 DPI 卡片尺寸 + 实时缩略图** | 基础 | **支持**（窗口少时稍大清晰，窗口多时自动紧凑） |
| **体积与依赖** | — | **~485 KB 单文件便携版**，纯 Rust，零外部依赖 |
| **自动中英双语界面** | 系统自带 | **支持**（自动跟随 Windows 语言，也可在 `.ini` 手动指定） |

---

## ✨ 核心功能

- **液态玻璃 UI 与 DWM 实时缩略图**：高光描边、半透明毛玻璃背景、柔和阴影与实时窗口预览；右键托盘可随时开关「毛玻璃背景」。
- **极致流畅**：原生 GDI/DWM 渲染缓存与零 WebView 开销，面板弹出 **<70 ms**，连续切换重绘仅 **~6 ms**。
- **真·固定定序 & 可选按最近使用排序**：
  - **固定次序模式（默认）**：无论是否固定（Pin），**所有窗口与文件夹在切换时都绝不自动重排**、位置纹丝不动；存在已固定窗口时，按第一下 `Alt+Tab` 优先高亮第 1 个固定应用（已在第 1 个固定应用时切向第 2 个固定应用；若无其他固定项则回落到上一个用过的软件），兼得位置肌肉记忆与高频直达。
  - 右键窗口卡片可「固定此位置」或「取消固定」，让常用窗口置顶前排并在关闭重开后记住位置；同一分组内拖到卡片边缘即可自由调整顺序。
  - 习惯按最近使用排布？在托盘「功能开关」开启 **按最近使用排序**，所有窗口与文件夹统一按最近使用顺序排列（第 1 格为当前在用，第 2 格为上一次用，按 `Alt+Tab` 默认高亮第 2 格）；关闭后原有固定列表自动完整恢复。
- **Windows 11 风格自适应布局**：跟随系统 DPI，按当前主屏工作区与打开窗口数量自动调整卡片大小与行列（每行最多 7 个，窗口少时大卡片更清晰、多时平滑收紧），支持 `Page Up` / `Page Down` 与滚轮翻页。
- **极简托盘菜单与自动更新**：右键系统托盘图标仅保留 **功能开关**（`窗口文件夹`、`毛玻璃背景`、`按最近使用排序`、`自动检查更新`）、**开机自动启动**、**检查更新**、**退出定序**。内置零依赖 GitHub 自动更新（WinHTTP 继承系统代理 + SHA-256 哈希校验 + 无黑框原地热替换）。退出即刻恢复系统默认 `Alt+Tab`。

---

## 📁 窗口文件夹

把经常配合使用的多个窗口合并为一张文件夹卡片，一次 `Alt+Tab` 同时调出：

<div align="center">
  <img src="docs/assets/preview-folder-zh.png" alt="定序 窗口文件夹功能" width="840" />
</div>

- **拖到中央合并**：按住 `Alt`，把一张卡片拖到另一张卡片**中央**，看到「新建文件夹」后松手即可合并。
- **继续加入**：把其他窗口拖到已有文件夹中央即可加入。
- **一键整组调出**：选中文件夹后松开 `Alt` 或单击，组内已打开/最小化的窗口会一起恢复到前台。
- **小窗优先与防插队**：切到文件夹时，**较小窗口**（如微信、笔记）会自动显示在**较大窗口、最大化或全屏窗口**前面，同时将组内窗口紧邻串联，避免无关软件夹在中间遮挡。
- **安全整理**：右键文件夹可移出单个成员或解散文件夹，均不会关闭窗口。

---

## ⌨️ 快捷键与手势

| 操作 | 说明 |
| :--- | :--- |
| `Alt + Tab` / `Alt + Shift + Tab` | 呼出面板并正向 / 反向选择，松开 `Alt` 确认切换 |
| 方向键 / `Page Up` / `Page Down` / 鼠标滚轮 | 按住 `Alt` 时在网格中移动或翻页 |
| `Esc` | 取消切换 |
| `Ctrl + Alt + Tab` | 原样保留给 Windows 系统 |
| **单击卡片** | 立即切换到目标窗口或文件夹 |
| **点击卡片右上角 `×`** | 关闭对应窗口（文件夹卡片隐藏关闭按钮以防误关整组） |
| **拖到卡片边缘** | 在同固定分区内调整顺序 |
| **拖到卡片中央** | 新建文件夹或加入已有文件夹 |
| **右键卡片** | 固定 / 取消固定、新建文件夹、加入、移出成员或解散文件夹 |

---

## 🚀 快速开始

1. 前往 [**GitHub Releases**](https://github.com/winstonewen/WindowLoop/releases/latest) 下载 `WindowLoop.exe`（或便携 `.zip` 压缩包）。
2. 双击运行 `WindowLoop.exe`，系统托盘出现蓝色双窗口图标即可开始使用 `Alt+Tab`。
3. （可选）右键托盘图标勾选 **开机自动启动**（仅写入当前用户的 `HKCU\...\Run` 启动项，不安装系统服务）。

> **关于 Windows SmartScreen 提示**：由于开源个人项目未购买商业代码签名证书，首次运行可能弹出 SmartScreen 提示。所有发布产物均由 [GitHub Actions](.github/workflows/release.yml) 在云端自动构建并附带 `SHA256SUMS.txt` 校验文件，你也可以直接从源码自行编译。

---

## 🌐 语言与便携配置

所有配置文件均保存在 `WindowLoop.exe` 同目录，拷贝文件夹即可完整迁移：

- **`WindowLoop.ini`**：保存功能开关（`folders`、`glass`、`pin_mru`、`auto_update`）和可选语言覆盖。
  - 默认自动跟随 Windows 系统显示语言（中文系统显示中文「定序」，其他语言系统显示英文 `WindowLoop`）。
  - 如需手动指定界面语言，可在 `WindowLoop.ini` 中加入 `lang=en` 或 `lang=zh`：
    ```ini
    [features]
    folders=1
    glass=1
    lang=zh
    ```
- **`WindowLoop.order`**：保存程序路径、固定标记和文件夹成员关系。**不记录窗口标题、键盘输入和缩略图内容。**

---

## 🔒 隐私与安全

- **完全离线**：零网络请求、零遥测上报、零后台联网更新。
- **无需管理员权限**：不安装系统服务，退出程序即刻恢复 Windows 原生 `Alt+Tab`。
- **极简依赖**：除 `windows-sys` 外零第三方 crate 依赖，全部源码公开可审计。

---

## 🛠️ 从源码编译

环境要求：64 位 Windows 11 / 10 与 [Rust 工具链](https://rustup.rs/)（`rust-toolchain.toml` 自动配置 `stable-x86_64-pc-windows-gnu`）。

```powershell
# 运行全量单元测试 + Release 编译，输出到 release\WindowLoop.exe
.\build.ps1

# 编译后额外执行离屏 --verify 自检
.\build.ps1 -Verify
```

或直接使用 Cargo：

```powershell
cargo test --locked
cargo build --release --locked
```

---

## 📄 开源协议

本项目基于 [MIT License](LICENSE) 开源。

<div align="center">
  <sub>如果「定序」让你的 Windows 切换体验更顺手，欢迎点一个 ⭐ Star 支持！</sub>
</div>
