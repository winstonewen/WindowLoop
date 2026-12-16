<#
.SYNOPSIS
    构建并测试「定序（WindowLoop）」独立 Rust 项目。
.DESCRIPTION
    默认执行全量单元测试（cargo test --locked）、Release 编译（cargo build --release --locked），
    并将产物复制到 release\WindowLoop.exe。
.PARAMETER SkipTest
    跳过单元测试，仅执行 Release 编译与复制。
.PARAMETER Verify
    构建完成后在临时目录运行 release\WindowLoop.exe --verify 自检并清理临时文件。
#>
[CmdletBinding()]
param(
    [switch]$SkipTest,
    [switch]$Verify
)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$releaseDir = Join-Path $root 'release'
$outExe = Join-Path $releaseDir 'WindowLoop.exe'

# MinGW ld on Windows does not support non-ASCII paths in output arguments.
# Use an ASCII target directory under LOCALAPPDATA unless CARGO_TARGET_DIR is already set.
if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'WindowLoop\target'
}
$targetDir = $env:CARGO_TARGET_DIR

Push-Location $root
try {
    if (-not $SkipTest) {
        Write-Host '==> Running unit tests (cargo test --locked)...' -ForegroundColor Cyan
        cargo test --locked
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    Write-Host '==> Building release binary (cargo build --release --locked)...' -ForegroundColor Cyan
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null
    Copy-Item (Join-Path $targetDir 'release\WindowLoop.exe') $outExe -Force

    $info = Get-Item $outExe
    Write-Host "==> Output: $($info.FullName) ($($info.Length) bytes, $($info.LastWriteTime))" -ForegroundColor Green

    if ($Verify) {
        Write-Host '==> Running --verify in temporary directory...' -ForegroundColor Cyan
        $tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("WindowLoop-verify-" + [System.Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
        Push-Location $tmpDir
        try {
            & $outExe --verify
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
            $verifyTxt = Join-Path $tmpDir 'verify.txt'
            if (Test-Path $verifyTxt) {
                Get-Content $verifyTxt
            }
        }
        finally {
            Pop-Location
            Remove-Item -Path $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
finally {
    Pop-Location
}
