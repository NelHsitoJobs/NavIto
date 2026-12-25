$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    function Get-TomlPackageVersion {
        param([string]$Path)
        $inPackage = $false
        foreach ($line in Get-Content -LiteralPath $Path) {
            $trimmed = $line.Trim()
            if ($trimmed -match '^\[([^\]]+)\]$') {
                $inPackage = ($Matches[1].Trim() -eq 'package')
                continue
            }
            if ($inPackage -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
                return $Matches[1]
            }
        }
        return $null
    }

    function Get-TomlTopVersion {
        param([string]$Path)
        foreach ($line in Get-Content -LiteralPath $Path) {
            $trimmed = $line.Trim()
            if ($trimmed -match '^\[') {
                break
            }
            if ($trimmed -match '^version\s*=\s*"([^"]+)"') {
                return $Matches[1]
            }
        }
        return $null
    }

    $cargoVer = Get-TomlPackageVersion -Path (Join-Path $repoRoot "Cargo.toml")
    $packagerVer = Get-TomlTopVersion -Path (Join-Path $repoRoot "Packager.toml")

    if ([string]::IsNullOrWhiteSpace($cargoVer)) {
        throw "Could not read [package].version from Cargo.toml"
    }
    if ([string]::IsNullOrWhiteSpace($packagerVer)) {
        throw "Could not read version from Packager.toml"
    }
    if ($cargoVer -ne $packagerVer) {
        throw "Version mismatch: Cargo.toml has '$cargoVer' but Packager.toml has '$packagerVer'"
    }

    $ver = $cargoVer
    Write-Host "Preparing NavIto release v$ver..." -ForegroundColor Cyan

    Write-Host "Running cargo test..."
    & cargo test
    if ($LASTEXITCODE -ne 0) {
        throw "cargo test failed with exit code $LASTEXITCODE"
    }

    Write-Host "Running cargo build --release..."
    & cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE"
    }

    Write-Host "Running cargo packager --release --formats wix..."
    & cargo packager --release --formats wix
    if ($LASTEXITCODE -ne 0) {
        throw "cargo packager failed with exit code $LASTEXITCODE"
    }

    $msiMatch = Get-ChildItem -Path ".\dist" -Filter "navito*$ver*.msi" -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if ($null -eq $msiMatch) {
        throw "Could not locate .\dist\navito*$ver*.msi after packaging"
    }

    $releaseDir = ".\releases\v$ver"
    if (-not (Test-Path -LiteralPath $releaseDir)) {
        New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null
    }

    $msiName = "navito-$ver-x86_64.msi"
    $msiDest = Join-Path $releaseDir $msiName
    Copy-Item -LiteralPath $msiMatch.FullName -Destination $msiDest -Force

    $exePath = ".\target\release\navito.exe"
    if (-not (Test-Path -LiteralPath $exePath)) {
        throw "Release binary not found at $exePath"
    }
    $zipName = "navito-windows-x64.zip"
    $zipDest = Join-Path $releaseDir $zipName
    Compress-Archive -Path $exePath -DestinationPath $zipDest -Force

    $zipHash = (Get-FileHash -LiteralPath $zipDest -Algorithm SHA256).Hash.ToLowerInvariant()
    $msiHash = (Get-FileHash -LiteralPath $msiDest -Algorithm SHA256).Hash.ToLowerInvariant()

    $sumsPath = Join-Path (Resolve-Path -LiteralPath $releaseDir).Path "SHA256SUMS.txt"
    $sumsContent = "$zipHash  $zipName`n$msiHash  $msiName`n"
    [System.IO.File]::WriteAllText($sumsPath, $sumsContent, [System.Text.Encoding]::ASCII)

    $gitignorePath = Join-Path $repoRoot ".gitignore"
    $hasReleasesIgnore = $false
    if (Test-Path -LiteralPath $gitignorePath) {
        foreach ($line in Get-Content -LiteralPath $gitignorePath) {
            if ($line.Trim() -eq "releases/" -or $line.Trim() -eq "/releases/") {
                $hasReleasesIgnore = $true
                break
            }
        }
    }
    if (-not $hasReleasesIgnore) {
        Add-Content -LiteralPath $gitignorePath -Value "`nreleases/" -Encoding ASCII
        Write-Host "Added releases/ to .gitignore"
    }

    $zipInfo = Get-Item -LiteralPath $zipDest
    $msiInfo = Get-Item -LiteralPath $msiDest
    $sumsInfo = Get-Item -LiteralPath $sumsPath

    Write-Host ""
    Write-Host "Release v$ver artifacts ready:" -ForegroundColor Green
    Write-Host ("  {0} ({1:N0} bytes)  SHA256: {2}" -f $zipInfo.FullName, $zipInfo.Length, $zipHash)
    Write-Host ("  {0} ({1:N0} bytes)  SHA256: {2}" -f $msiInfo.FullName, $msiInfo.Length, $msiHash)
    Write-Host ("  {0} ({1:N0} bytes)" -f $sumsInfo.FullName, $sumsInfo.Length)
}
finally {
    Pop-Location
}
