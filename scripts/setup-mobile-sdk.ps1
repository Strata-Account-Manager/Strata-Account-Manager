<#
.SYNOPSIS
  Checks local prerequisites for optional Tauri v2 Android/iOS mobile builds of Strata Account Manager (SAM).
  This script NEVER installs SDKs silently; it inspects your environment and prints exact opt-in commands.
.NOTES
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-13): Initial read-only mobile SDK prerequisite checker.
#>

$ErrorActionPreference = "Stop"

Write-Host "=== Strata Account Manager (SAM) — Mobile Build Prerequisite Check ===" -ForegroundColor Cyan

$checks = @(
    @{ Name = "rustc"; Cmd = "rustc" },
    @{ Name = "cargo"; Cmd = "cargo" },
    @{ Name = "rustup"; Cmd = "rustup" },
    @{ Name = "pnpm"; Cmd = "pnpm" },
    @{ Name = "java (JDK 17+)"; Cmd = "java" },
    @{ Name = "adb (Android SDK)"; Cmd = "adb" }
)

foreach ($item in $checks) {
    $found = Get-Command $item.Cmd -ErrorAction SilentlyContinue
    if ($found) {
        Write-Host ("[OK]      " + $item.Name + " -> " + $found.Source) -ForegroundColor Green
    } else {
        Write-Host ("[MISSING] " + $item.Name) -ForegroundColor Yellow
    }
}

Write-Host ""
Write-Host "Environment Variables:" -ForegroundColor Cyan
Write-Host ("  ANDROID_HOME = " + ($env:ANDROID_HOME -as [string]))
Write-Host ("  NDK_HOME     = " + ($env:NDK_HOME -as [string]))
Write-Host ""
Write-Host "Opt-in next steps (run manually only when ready to build Android APK):" -ForegroundColor Cyan
Write-Host "  1. rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android"
Write-Host "  2. cargo install tauri-cli --version ^2"
Write-Host "  3. cargo tauri android init"
Write-Host "  4. cargo tauri android build --apk"
