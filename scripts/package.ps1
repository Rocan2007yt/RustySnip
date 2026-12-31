<#
.SYNOPSIS
  Empaqueta RustySnip para distribución (Hito 5): ZIP portable, ZIP de
  setup por usuario (install.ps1) y, si NSIS está disponible,
  RustySnip-Setup.exe. Genera dist\SHA256SUMS.txt con los hashes.

  Uso:
    powershell -ExecutionPolicy Bypass -File scripts\package.ps1 [-SkipBuild]

  Salidas (dist\):
    RustySnip-<version>-portable.zip    (exe + README + LICENSE, sin instalar)
    RustySnip-<version>-setup.zip       (exe + install/uninstall.ps1, por usuario)
    RustySnip-<version>-windows-x64-Setup.exe (NSIS)
    SHA256SUMS.txt
#>
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    if (-not $SkipBuild) {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw "cargo build --release falló ($LASTEXITCODE)" }
    }

    $exe = Join-Path $root 'target\release\rustysnip.exe'
    if (-not (Test-Path -LiteralPath $exe)) {
        throw "No se encuentra $exe. Compila primero (sin -SkipBuild)."
    }

    $versionLine = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $versionLine) { throw 'No se pudo leer la versión de Cargo.toml' }
    $version = $versionLine.Matches[0].Groups[1].Value

    $dist = Join-Path $root 'dist'
    $portableStage = Join-Path $dist 'staging-portable\RustySnip'
    $setupStage = Join-Path $dist 'staging-setup'
    foreach ($stage in @($portableStage, $setupStage)) {
        if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
        New-Item -ItemType Directory -Force -Path $stage | Out-Null
    }

    # ZIP portable: carpeta RustySnip/ con exe + README + LICENSE.
    Copy-Item -LiteralPath $exe -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/DISTRIBUTION_NOTICE.md') -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/THIRD_PARTY_NOTICES.md') -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'Cargo.lock') -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/RELEASE_SOURCE_COMPLIANCE.md') -Destination $portableStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/RELEASE_WORKFLOW.md') -Destination $portableStage -Force
    & python (Join-Path $root 'scripts/collect-rust-notices.py') (Join-Path $portableStage 'rust-notices')
    if ($LASTEXITCODE -ne 0) { throw 'Rust notice inventory failed' }
    $portableZip = Join-Path $dist "RustySnip-$version-portable.zip"
    if (Test-Path -LiteralPath $portableZip) { Remove-Item -LiteralPath $portableZip -Force }
    Compress-Archive -Path (Join-Path $dist 'staging-portable\RustySnip') -DestinationPath $portableZip

    # ZIP de setup por usuario: exe + scripts de instalación en la raíz.
    Copy-Item -LiteralPath $exe -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/DISTRIBUTION_NOTICE.md') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/THIRD_PARTY_NOTICES.md') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'Cargo.lock') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/RELEASE_SOURCE_COMPLIANCE.md') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'docs/RELEASE_WORKFLOW.md') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $portableStage 'rust-notices') -Destination $setupStage -Recurse -Force
    Copy-Item -LiteralPath (Join-Path $root 'scripts\install.ps1') -Destination $setupStage -Force
    Copy-Item -LiteralPath (Join-Path $root 'scripts\uninstall.ps1') -Destination $setupStage -Force
    $setupZip = Join-Path $dist "RustySnip-$version-setup.zip"
    if (Test-Path -LiteralPath $setupZip) { Remove-Item -LiteralPath $setupZip -Force }
    Compress-Archive -Path (Join-Path $setupStage '*') -DestinationPath $setupZip

    # Official installer: pinned NSIS in CI (no Inno commercial-use terms).
    $setupExe = $null
    $makensis = $env:NSIS_MAKENSIS
    $copying = $env:NSIS_COPYING
    if ([string]::IsNullOrWhiteSpace($makensis)) {
        $command = Get-Command makensis.exe -ErrorAction SilentlyContinue
        if ($command) { $makensis = $command.Source }
    }
    if ($makensis -and (Test-Path -LiteralPath $makensis)) {
        if ([string]::IsNullOrWhiteSpace($copying)) {
            $compilerDir = Split-Path -Parent $makensis
            $candidate = Join-Path $compilerDir 'COPYING'
            if (-not (Test-Path -LiteralPath $candidate)) {
                $candidate = Join-Path (Split-Path -Parent $compilerDir) 'COPYING'
            }
            $copying = $candidate
        }
        if (-not (Test-Path -LiteralPath $copying)) { throw "No se encontró COPYING de NSIS; no se generará Setup.exe sin la licencia del empaquetador." }
        Copy-Item -LiteralPath $copying -Destination (Join-Path $setupStage 'NSIS-COPYING.txt') -Force
        $candidate = Join-Path $dist "RustySnip-$version-windows-x64-Setup.exe"
        if (Test-Path -LiteralPath $candidate) { Remove-Item -LiteralPath $candidate -Force }
        & $makensis "/DAPP_VERSION=$version" "/V3" (Join-Path $root 'installer\RustySnip.nsi')
        if ($LASTEXITCODE -ne 0) { throw "NSIS falló ($LASTEXITCODE)." }
        if (-not (Test-Path -LiteralPath $candidate)) { throw "NSIS no creó Setup.exe." }
        $setupExe = $candidate
    } else {
        Write-Host 'makensis (NSIS) no encontrado: se omite Setup.exe (usa el ZIP portable).'
    }

    # Checksums SHA-256.
    $artifacts = @($portableZip, $setupZip)
    if ($setupExe) { $artifacts += $setupExe }
    $lines = foreach ($artifact in $artifacts) {
        $hash = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path -Leaf $artifact)"
    }
    $sumsPath = Join-Path $dist 'SHA256SUMS.txt'
    $lines | Set-Content -LiteralPath $sumsPath -Encoding ascii

    Write-Host ''
    Write-Host "Versión: $version"
    foreach ($artifact in $artifacts) {
        $hash = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        Write-Host ("{0}  {1}" -f $hash, (Split-Path -Leaf $artifact))
    }
    Write-Host "Checksums: $sumsPath"
} finally {
    Pop-Location
}
