<#
.SYNOPSIS
    Turns on the Git guards of this repository (core.hooksPath = tools/hooks). Run it once after a clone.
.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools/Install-GitHooks.ps1
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
git -C $root config core.hooksPath tools/hooks
if ($LASTEXITCODE -ne 0) { throw 'git config failed' }
Write-Host "Git guards on: $(git -C $root config core.hooksPath)"
