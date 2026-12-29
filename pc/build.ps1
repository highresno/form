# Builds the program on his PC, for the update button and for setup.ps1 (docs/updates.md).
#   build.ps1 -Folder <where the tools and what is built lie>
# It lies in the project, so that the way to build always fits what is built. Everything it fetches is put in that folder,
# except Rust, which has a place of its own. What is built is `Form.exe` there.
param([Parameter(Mandatory)][string]$Folder, [string]$Kind = 'quick')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
# He goes on working meanwhile. What is started from here gets the same.
(Get-Process -Id $PID).PriorityClass = 'BelowNormal'

$rust = '1.97.0-x86_64-pc-windows-gnu'
# The compiler for C and the linker, in one packed file. The same as for Create, whose copy is used when it is there.
$tools = 'winlibs-x86_64-posix-seh-gcc-16.2.0-llvm-23.1.3-mingw-w64msvcrt-14.0.0-r3'
$tools_from = "https://github.com/brechtsanders/winlibs_mingw/releases/download/16.2.0posix-23.1.3-14.0.0-msvcrt-r3/$tools.zip"
$tools_sum = '20d9ad1f219e95c8f7c465b21a0e0b05840c631fc1dcc2d81b9c1ed4217189e6'

$source = Split-Path $PSScriptRoot
New-Item -ItemType Directory -Force $Folder | Out-Null
$Folder = (Resolve-Path $Folder).Path

# Unpacked beside its place and then moved: one that was cut off is never taken for a whole one.
function Get-Tools {
    $create = Join-Path $env:LOCALAPPDATA 'Programs\video_app\build\tools\mingw64\bin'
    if (Test-Path (Join-Path $create 'gcc.exe')) { return $create }
    $place = Join-Path $Folder 'tools'
    $bin = Join-Path $place 'mingw64\bin'
    if (Test-Path $bin) { return $bin }
    Write-Host 'Fetching tools'
    $half = Join-Path $Folder 'half'
    if (Test-Path $half) { Remove-Item -Recurse -Force $half }
    New-Item -ItemType Directory $half | Out-Null
    $file = Join-Path $Folder 'half.packed'
    & curl.exe --fail --silent --show-error --location --retry 3 --output $file $tools_from
    if ($LASTEXITCODE) { throw "$tools_from could not be fetched" }
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $tools_sum) { throw 'The tools are damaged' }
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $half
    if ($LASTEXITCODE) { throw 'The tools could not be unpacked' }
    Remove-Item $file
    if (Test-Path $place) { Remove-Item -Recurse -Force $place }
    Move-Item $half $place
    $bin
}

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
if (-not ((& rustup toolchain list) -match [regex]::Escape($rust))) {
    Write-Host "Fetching Rust $rust"
    & rustup toolchain install $rust --profile minimal --no-self-update
    if ($LASTEXITCODE) { throw 'Rust could not be fetched' }
}
$bin = Get-Tools
$env:PATH = "$bin;$env:PATH"
$env:RUSTUP_TOOLCHAIN = $rust
$env:CARGO_TARGET_DIR = Join-Path $Folder 'target'
Set-Location $source
# What cargo says goes on to the app, which counts the parts.
& cargo build --locked --profile $Kind -p app --message-format=json-render-diagnostics
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Copy-Item (Join-Path $env:CARGO_TARGET_DIR "$Kind\form.exe") (Join-Path $Folder 'Form.exe') -Force
