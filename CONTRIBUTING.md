# Contributing to WindowLoop

Thank you for considering contributing to **WindowLoop (定序)**!

## Development Environment

- **OS**: Windows 11 (or Windows 10) x64
- **Toolchain**: Rust (`stable-x86_64-pc-windows-gnu`, managed automatically via [`rust-toolchain.toml`](rust-toolchain.toml))

## Building & Testing

```powershell
# Run all unit tests and build the release binary into release\WindowLoop.exe
.\build.ps1

# Run unit tests + release build + offscreen UI self-verification
.\build.ps1 -Verify

# Run the interactive desktop folder-stacking integration test
cargo test --locked -- --ignored --exact folders::tests::restore_folder
```

> **Note**: If your checkout path contains non-ASCII characters on Windows, `build.ps1` automatically routes `CARGO_TARGET_DIR` to `%LOCALAPPDATA%\WindowLoop\target` to avoid MinGW `ld` path encoding issues.

## Guidelines

- Keep the binary tiny, fast, and dependency-free beyond `windows-sys`.
- All user-visible strings must support both English and Chinese via `src/i18n.rs`.
- Add unit tests for new ordering, layout, or settings logic and ensure `cargo test --locked` passes with zero warnings.
- Never add network telemetry, background Windows services, or undocumented hooks.

## Pull Requests

1. Fork the repository and create a focused branch (`feat/...` or `fix/...`).
2. Keep changes minimal, readable, and well-tested.
3. Describe the problem, your approach, and how you tested it in the PR description.
