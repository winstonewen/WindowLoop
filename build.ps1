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
.PARAMETER Restart
    测试与编译全部通过后，自动通知正在运行的旧版定序优雅退出（--quit）、覆盖 release\WindowLoop.exe 并在交互式桌面上重新启动。
#>
[CmdletBinding()]
param(
    [switch]$SkipTest,
    [switch]$Verify,
    [switch]$Restart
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

    $builtExe = Join-Path $targetDir 'release\WindowLoop.exe'

    if ($Restart) {
        $running = Get-Process WindowLoop -ErrorAction SilentlyContinue
        if ($running) {
            Write-Host '==> Requesting running WindowLoop instance to quit gracefully (--quit)...' -ForegroundColor Cyan
            Start-Process -FilePath $builtExe -ArgumentList '--quit' -Wait
            $deadline = (Get-Date).AddSeconds(3)
            while ((Get-Process WindowLoop -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
                Start-Sleep -Milliseconds 50
            }
            $leftover = Get-Process WindowLoop -ErrorAction SilentlyContinue
            if ($leftover) {
                Write-Warning 'Running instance did not exit in time; forcing termination.'
                $leftover | Stop-Process -Force
                Start-Sleep -Milliseconds 200
            }
        }
    }

    New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null
    Copy-Item $builtExe $outExe -Force

    $info = Get-Item $outExe
    Write-Host "==> Output: $($info.FullName) ($($info.Length) bytes, $($info.LastWriteTime))" -ForegroundColor Green

    if ($Verify) {
        Write-Host '==> Running --verify in temporary directory...' -ForegroundColor Cyan
        $tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("WindowLoop-verify-" + [System.Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
        Push-Location $tmpDir
        try {
            $vp = Start-Process -FilePath $outExe -ArgumentList '--verify' -WorkingDirectory $tmpDir -Wait -PassThru
            if ($vp.ExitCode -ne 0) { exit $vp.ExitCode }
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

    if ($Restart) {
        $desktopName = ''
        try {
            Add-Type -TypeDefinition 'using System; using System.Text; using System.Runtime.InteropServices; public static class WlDesk { [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId(); [DllImport("user32.dll")] public static extern IntPtr GetThreadDesktop(uint tid); [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool GetUserObjectInformationW(IntPtr hObj, int nIndex, StringBuilder pvInfo, uint nLength, out uint lpnLengthNeeded); public static string Name() { var sb = new StringBuilder(128); uint n; GetUserObjectInformationW(GetThreadDesktop(GetCurrentThreadId()), 2, sb, 256, out n); return sb.ToString(); } }' -ErrorAction SilentlyContinue
            $desktopName = [WlDesk]::Name()
        } catch {}
        if ($desktopName -eq 'Default') {
            Write-Host '==> Relaunching release\WindowLoop.exe on interactive desktop...' -ForegroundColor Cyan
            Start-Process -FilePath $outExe -WorkingDirectory $releaseDir
            Start-Sleep -Milliseconds 400
            $proc = Get-Process WindowLoop -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($proc) {
                Write-Host "==> Running: PID $($proc.Id)" -ForegroundColor Green
            }
        } else {
            Write-Warning "Current shell is on non-interactive desktop '$desktopName'; please double-click release\WindowLoop.exe manually."
        }
    }
}
finally {
    Pop-Location
}
