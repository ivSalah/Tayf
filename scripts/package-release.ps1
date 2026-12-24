$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $toml = Get-Content (Join-Path $root "Cargo.toml") -Raw
    if ($toml -match 'version\s*=\s*"([^"]+)"') {
        $ver = $matches[1]
    } else {
        throw "Could not read version from Cargo.toml"
    }

    Write-Host "==> Packaging Tayf v$ver..." -ForegroundColor Cyan
    $exe = Join-Path $root "target\release\tayf.exe"
    if (-not (Test-Path $exe)) {
        throw "target\release\tayf.exe not found. Run 'cargo build --release' first."
    }

    $dist = Join-Path $root "dist"
    $stage = Join-Path $dist "stage"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null

    Copy-Item $exe (Join-Path $stage "tayf.exe")
    Copy-Item (Join-Path $root "README.md") $stage
    Copy-Item (Join-Path $root "LICENSE") $stage
    Copy-Item (Join-Path $root "CHANGELOG.md") $stage

    $zipName = "Tayf-v$ver-win64.zip"
    $zipPath = Join-Path $dist $zipName
    if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
    Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zipPath -Force

    $sha = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
    "$sha  $zipName" | Set-Content -Encoding utf8 (Join-Path $dist "SHA256SUMS.txt")
    Remove-Item $stage -Recurse -Force

    Write-Host "OK: $zipPath" -ForegroundColor Green
    Write-Host "SHA256: $sha" -ForegroundColor DarkGray
} finally {
    Pop-Location
}
