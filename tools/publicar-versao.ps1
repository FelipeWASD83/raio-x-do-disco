# Publishes the version in Cargo.toml as a GitHub release, which is where the button inside the app
# looks for updates. Publishing is the owner's decision.
#   powershell -ExecutionPolicy Bypass -File tools\publicar-versao.ps1          shows and asks
#   powershell -ExecutionPolicy Bypass -File tools\publicar-versao.ps1 -Yes     does not ask
# The commit of the version has to be on GitHub already: the tag is created on it.
param([switch]$Yes)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$name = "raio-x-do-disco"
$repo = "FelipeWASD83/$name"

$version = (Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$tag = "v$version"
$changelog = Get-Content (Join-Path $root "CHANGELOG.md") -Raw -Encoding UTF8
$m = [regex]::Match($changelog, "(?ms)^## $([regex]::Escape($version)) [^\r\n]*\r?\n(.*?)(?=^## |\z)")
if (-not $m.Success) { throw "CHANGELOG.md has no entry for $version" }
$notes = $m.Groups[1].Value.Trim()

# "release not found" is the normal case here, and 5.1 would stop on its stderr.
$ErrorActionPreference = "Continue"
& gh release view $tag --repo $repo 2>&1 | Out-Null
$published = $LASTEXITCODE -eq 0
$dirty = git -C $root status --porcelain --untracked-files=no
$commit = git -C $root rev-parse HEAD
& gh api "repos/$repo/commits/$commit" --silent 2>&1 | Out-Null
$pushed = $LASTEXITCODE -eq 0
$ErrorActionPreference = "Stop"
if ($published) { Write-Host "$tag is already published."; exit 0 }
if ($dirty) { throw "There are changes without commit" }
if (-not $pushed) { throw "Commit $commit is not on GitHub: push it first" }

Push-Location $root
cargo build --release --locked
$code = $LASTEXITCODE
Pop-Location
if ($code -ne 0) { throw "cargo build failed" }
$exe = Join-Path $root "target\release\$name.exe"
if ((Get-Item $exe).VersionInfo.ProductVersion -ne $version) { throw "$name.exe does not carry version $version" }

$zip = Join-Path $env:TEMP "$name-$version.zip"
Remove-Item $zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path $exe, (Join-Path $root "LICENSE") -DestinationPath $zip
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()

Write-Host "Release $tag for $repo"
Write-Host "  package: $zip ($([math]::Round((Get-Item $zip).Length / 1MB, 1)) MB, sha256 $hash)"
Write-Host $notes
if (-not $Yes -and (Read-Host "Publish? (s/n)") -ne "s") { Write-Host "Nothing published."; exit 1 }
$notesFile = Join-Path $env:TEMP "$name-notes.md"
[IO.File]::WriteAllText($notesFile, $notes)
& gh release create $tag $zip --repo $repo --target $commit --title "Raio-X do Disco $version" --notes-file $notesFile
$code = $LASTEXITCODE
Remove-Item $zip, $notesFile -Force -ErrorAction SilentlyContinue
if ($code -ne 0) { throw "gh release create failed" }
Write-Host "Published $tag."
