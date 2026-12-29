# Puts the app on this PC, with shortcuts on the Start menu and the desktop. After that it updates itself: the button
# builds what has changed here (docs/updates.md). Can be run again at any time. Paste in PowerShell:
#   irm https://raw.githubusercontent.com/highresno/form/experimental/setup.ps1 | iex
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $name = 'Form'
    $channel = 'experimental'
    $builds = "https://github.com/highresno/form/releases/download/build-$channel"
    $from = if ($env:FORM_FROM) { $env:FORM_FROM } else { 'https://github.com/highresno/form' }

    $folder = Join-Path $env:LOCALAPPDATA "Programs\$name"
    $program = Join-Path $folder "$name.exe"
    $new = Join-Path $folder 'setup.exe.part'
    function Test-Open { @(Get-Process $name -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $program }).Count -gt 0 }
    if (Test-Open) { throw "Close $name and run this again." }
    New-Item -ItemType Directory -Force $folder | Out-Null

    $built = $null
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $missing = @('git', 'rustup' | Where-Object { -not (Get-Command $_ -ErrorAction SilentlyContinue) })
    if ($missing) {
        Write-Host "Not here: $($missing -join ', '). $name is fetched finished instead."
    } else {
        $build = Join-Path $folder 'build'
        $source = Join-Path $build 'src'
        if (-not (Test-Path (Join-Path $source '.git'))) {
            git -c core.autocrlf=false clone --quiet --single-branch --branch $channel --config core.autocrlf=false $from $source
        }
        git -C $source fetch --quiet origin "+refs/heads/${channel}:refs/remotes/origin/$channel"
        git -C $source checkout --quiet --force --detach "origin/$channel"
        if ($LASTEXITCODE) { throw 'The project could not be fetched. Run this again.' }
        $env:APP_CHANNEL = $channel
        $env:APP_COMMIT = (git -C $source rev-parse HEAD).Trim()
        Write-Host "Building $name. The first time takes some minutes."
        powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $source 'pc\build.ps1') -Folder $build |
            Where-Object { $_ -notmatch '^\{' } | ForEach-Object { Write-Host $_ }
        if (-not $LASTEXITCODE) { $built = Join-Path $build "$name.exe" }
        Remove-Item Env:APP_CHANNEL, Env:APP_COMMIT
        if (-not $built) { Write-Host "It could not be built. $name is fetched finished instead." }
    }
    if ($built) {
        Copy-Item $built $new -Force
    } else {
        $list = curl.exe -fsSL "$builds/build.json"
        if ($LASTEXITCODE) { throw "There is no finished $name yet. It needs git and rustup to be built here." }
        $finished = $list -join "`n" | ConvertFrom-Json
        curl.exe -fL --progress-bar -o $new "$builds/$($finished.file)"
        if ((Get-FileHash $new -Algorithm SHA256).Hash -ne $finished.sha256) { throw 'The download is damaged. Run this again.' }
    }
    if (Test-Open) { throw "Close $name and run this again." }
    Move-Item -Force $new $program

    $shell = New-Object -ComObject WScript.Shell
    foreach ($place in 'Programs', 'Desktop') {
        $link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath($place)) "$name.lnk"))
        $link.TargetPath = $program
        $link.WorkingDirectory = $folder
        $link.Save()
    }
    Start-Process $program
    Write-Host "$name is ready. Start it from the desktop or the Start menu from now on."
}
