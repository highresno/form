# Puts a finished program on GitHub, for a PC that does not build it itself. Once in a while, from his PC, with `gh`
# signed in. Never from GitHub Actions (docs/updates.md).
#   publish.ps1 [-Channel experimental|stable] [-OnlyLook]
param([ValidateSet('experimental', 'stable')][string]$Channel = 'experimental', [switch]$OnlyLook)
$ErrorActionPreference = 'Stop'
$repo = 'highresno/form'
$release = "build-$Channel"
$branch = if ($Channel -eq 'stable') { 'main' } else { 'experimental' }
$source = Split-Path $PSScriptRoot
$folder = Join-Path (Split-Path $source) "publish"
$utf8 = New-Object System.Text.UTF8Encoding $false
[Console]::OutputEncoding = $utf8

# In a folder of its own, so that what the app builds is left alone.
$tree = Join-Path $folder 'src'
if (-not (Test-Path (Join-Path $tree '.git'))) {
    git clone --quiet --config core.autocrlf=false "https://github.com/$repo" $tree
    if ($LASTEXITCODE) { throw 'The project could not be fetched.' }
}
git -C $tree fetch --quiet origin "+refs/heads/${branch}:refs/remotes/origin/$branch"
git -C $tree checkout --quiet --force --detach "origin/$branch"
if ($LASTEXITCODE) { throw 'The project could not be fetched.' }
$commit = (git -C $tree rev-parse HEAD).Trim()
$env:APP_CHANNEL = $Channel
$env:APP_COMMIT = $commit
powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $tree 'pc\build.ps1') -Folder $folder -Kind release |
    Where-Object { $_ -notmatch '^\{' }
if ($LASTEXITCODE) { throw 'It does not build.' }

$out = Join-Path $folder 'out'
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory $out | Out-Null
$file = "Form-$($commit.Substring(0, 12)).exe"
$program = Join-Path $out $file
Copy-Item (Join-Path $folder 'Form.exe') $program
$notes = @(git -C $tree log --no-merges -60 '--format=%H%x09%ct%x09%s' $commit | ForEach-Object {
    $part = $_ -split "`t", 3
    [ordered]@{ commit = $part[0]; made = [long]$part[1]; words = $part[2] }
})
$about = [ordered]@{
    commit = $commit; file = $file; bytes = (Get-Item $program).Length
    sha256 = (Get-FileHash $program -Algorithm SHA256).Hash.ToLower(); notes = $notes
}
[IO.File]::WriteAllText((Join-Path $out 'build.json'), ($about | ConvertTo-Json -Depth 4), $utf8)
Write-Host "Built $file"
if ($OnlyLook) { exit }

$ErrorActionPreference = 'Continue'
gh release view $release --repo $repo *> $null
if ($LASTEXITCODE) {
    gh release create $release --repo $repo --prerelease --target $commit --title $release --notes 'The newest finished build.'
}
# The program first: the description must never point at something that is not there.
gh release upload $release $program --repo $repo --clobber
if ($LASTEXITCODE) { throw 'It could not be put on GitHub.' }
gh release upload $release (Join-Path $out 'build.json') --repo $repo --clobber
if ($LASTEXITCODE) { throw 'It could not be put on GitHub.' }
Write-Host "$release is now $($commit.Substring(0, 7))"
