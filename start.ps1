# Prepares and starts POE2 Manager on a Windows PC, from a clone of this repository.
#
#   powershell -ExecutionPolicy Bypass -File start.ps1            check, build, start
#   powershell -ExecutionPolicy Bypass -File start.ps1 -NoLaunch  check and build only
#
# Anything after the script name that is not one of its own options goes to the app, for example
#   ... -File start.ps1 --hotkey shift+f4
#
# It installs nothing by itself: a missing tool is named with the command that installs it.
# It downloads Path of Building 2 (the version the app is tested with) next to its build
# files, in %LOCALAPPDATA%\poe2-manager. Works with Windows PowerShell 5.1 and later.
param(
    [switch]$NoLaunch,
    [string]$DataDir = (Join-Path $env:LOCALAPPDATA 'poe2-manager'),
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$AppArgs
)
$ErrorActionPreference = 'Stop'
$pobVersion = 'v0.27.0'
# What this tag names: a tag can be moved, a commit cannot.
$pobCommit = 'fe64d19f40608af7595d4a737441c7651aa33e2f'

function Test-Tool($name) { [bool](Get-Command $name -ErrorAction SilentlyContinue) }

# A tool installed a moment ago is on the saved PATH, not yet on this window's one.
$env:Path = @($env:Path,
    [Environment]::GetEnvironmentVariable('Path', 'Machine'),
    [Environment]::GetEnvironmentVariable('Path', 'User')) -join ';'

$missing = @()
if (-not (Test-Tool 'git')) { $missing += 'Git:  winget install --id Git.Git -e' }
if (-not (Test-Tool 'rustup')) { $missing += 'Rust:  winget install --id Rustlang.Rustup -e' }
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$tools = $null
if (Test-Path -LiteralPath $vswhere) {
    $tools = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
}
if (-not $tools) {
    $missing += 'C++ build tools (several GB):  winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
}
if ($missing) {
    Write-Host 'Missing on this PC. Run these commands, then start this script again:' -ForegroundColor Yellow
    $missing | ForEach-Object { Write-Host "  $_" }
    exit 1
}

$pob = Join-Path $DataDir "pob2-$pobVersion"
if (-not (Test-Path -LiteralPath (Join-Path $pob 'src\HeadlessWrapper.lua'))) {
    Write-Host "Downloading Path of Building 2 $pobVersion..."
    git clone --quiet --depth 1 --branch $pobVersion -c advice.detachedHead=false https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git $pob
    if ($LASTEXITCODE -ne 0) { Write-Host "Download failed. If $pob exists, delete it and try again." -ForegroundColor Red; exit 1 }
    if ((git -C $pob rev-parse HEAD) -ne $pobCommit) {
        Write-Host "What was downloaded in $pob is not the Path of Building 2 $pobVersion this app was tested with. It was not run: delete this folder." -ForegroundColor Red
        exit 1
    }
}

# This variable breaks the build of LuaJIT ("minilua is not recognized").
Remove-Item Env:NoDefaultCurrentDirectoryInExePath -ErrorAction SilentlyContinue
$env:CARGO_TARGET_DIR = Join-Path $DataDir 'target'
# The C++ variant of Rust, whatever this PC's default is: the other one lacks tools the app needs.
$pinned = Select-String -LiteralPath (Join-Path $PSScriptRoot 'rust-toolchain.toml') -Pattern '^\s*channel\s*=\s*"([^"]+)"'
$env:RUSTUP_TOOLCHAIN = $pinned.Matches[0].Groups[1].Value + '-x86_64-pc-windows-msvc'
rustup toolchain install $env:RUSTUP_TOOLCHAIN --profile minimal --no-self-update
if ($LASTEXITCODE -ne 0) { Write-Host 'Rust could not be prepared: the lines above say why.' -ForegroundColor Red; exit 1 }
Write-Host 'Building (several minutes the first time)...'
cargo build --release -p poe2-desktop --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { Write-Host 'The build failed: the lines above say why.' -ForegroundColor Red; exit 1 }

$app = Join-Path $env:CARGO_TARGET_DIR 'release\poe2-desktop.exe'
if ($NoLaunch) { Write-Host "Ready: $app"; exit 0 }

$env:POB2_SRC = Join-Path $pob 'src'
if (-not ($AppArgs -contains '--hotkey')) {
    $layout = (Get-ItemProperty 'HKCU:\Keyboard Layout\Preload' -ErrorAction SilentlyContinue).'1'
    $azerty = $layout -and $layout.EndsWith('040c')
    if ($azerty) { $key = 'the key right of M (u with a grave accent)' } else { $key = 'the key left of 1' }
    Write-Host "Overlay key: Shift + $key, while hovering an item in game."
}
if ($AppArgs) { & $app @AppArgs } else { & $app }
