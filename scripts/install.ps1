<#
.SYNOPSIS
  Instalador por usuario de RustySnip (sin privilegios de administrador).
.DESCRIPTION
  Copia rustysnip.exe (y README/LICENSE si están junto a este script) a
  %LOCALAPPDATA%\Programs\RustySnip, crea accesos directos en el menú
  Inicio (y Escritorio salvo -NoDesktopShortcut), registra la entrada de
  desinstalación en HKCU y, con -AutoStart, activa el inicio con Windows.

  Uso:
    powershell -ExecutionPolicy Bypass -File .\install.ps1
    powershell -ExecutionPolicy Bypass -File .\install.ps1 -AutoStart
#>
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\RustySnip'),
    [switch]$AutoStart,
    [switch]$NoDesktopShortcut
)

$ErrorActionPreference = 'Stop'
# Script histórico: el instalador oficial es NSIS. No sobrescribir una
# instalación gestionada por otro instalador.
$legacyInno = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{8F3A5C21-7E4B-4D2A-9C6E-1A2B3C4D5E6F}_is1'
$managed = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustySnip'
if ((Test-Path $legacyInno) -or ((Test-Path $managed) -and (Get-ItemProperty $managed).Installer -eq 'NSIS')) {
    throw 'Hay una instalación gestionada de RustySnip. Usa el Setup.exe oficial y no sobrescribas esta instalación con el script histórico.'
}

$srcDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$exeSrc = Join-Path $srcDir 'rustysnip.exe'
if (-not (Test-Path -LiteralPath $exeSrc)) {
    throw "No se encuentra rustysnip.exe junto a este script ($srcDir). Ejecuta primero scripts\package.ps1 o elige el ZIP de setup."
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -LiteralPath $exeSrc -Destination $InstallDir -Force
foreach ($extra in 'README.md', 'LICENSE') {
    $candidate = Join-Path $srcDir $extra
    if (Test-Path -LiteralPath $candidate) {
        Copy-Item -LiteralPath $candidate -Destination $InstallDir -Force
    }
}
$uninstallSrc = Join-Path $srcDir 'uninstall.ps1'
if (Test-Path -LiteralPath $uninstallSrc) {
    Copy-Item -LiteralPath $uninstallSrc -Destination $InstallDir -Force
}

$exe = Join-Path $InstallDir 'rustysnip.exe'

# Accesos directos
$shell = New-Object -ComObject WScript.Shell
function New-RustyShortcut([string]$LinkPath) {
    $shortcut = $shell.CreateShortcut($LinkPath)
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $InstallDir
    $shortcut.IconLocation = "$exe,0"
    $shortcut.Description = 'RustySnip'
    $shortcut.Save()
}
$startMenuLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'RustySnip.lnk'
New-RustyShortcut $startMenuLink
if (-not $NoDesktopShortcut) {
    $desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) 'RustySnip.lnk'
    New-RustyShortcut $desktopLink
}

# Entrada de desinstalación (HKCU, por usuario)
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustySnip'
New-Item -Path $uninstallKey -Force | Out-Null
$version = (Get-Item -LiteralPath $exe).VersionInfo.FileVersion
if ([string]::IsNullOrWhiteSpace($version)) { $version = '0.3.1' }
$uninstallScript = Join-Path $InstallDir 'uninstall.ps1'
$uninstallString = if (Test-Path -LiteralPath $uninstallScript) {
    "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$uninstallScript`""
} else {
    "cmd.exe /c rmdir /s /q `"$InstallDir`""
}
Set-ItemProperty -Path $uninstallKey -Name DisplayName -Value 'RustySnip'
Set-ItemProperty -Path $uninstallKey -Name DisplayVersion -Value $version
Set-ItemProperty -Path $uninstallKey -Name Publisher -Value 'RustySnip'
Set-ItemProperty -Path $uninstallKey -Name InstallLocation -Value $InstallDir
Set-ItemProperty -Path $uninstallKey -Name DisplayIcon -Value "$exe,0"
Set-ItemProperty -Path $uninstallKey -Name UninstallString -Value $uninstallString
Set-ItemProperty -Path $uninstallKey -Name NoModify -Value 1 -Type DWord
Set-ItemProperty -Path $uninstallKey -Name NoRepair -Value 1 -Type DWord

if ($AutoStart) {
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    Set-ItemProperty -Path $runKey -Name 'RustySnip' -Value "`"$exe`""
    Write-Host 'Inicio con Windows: activado.'
}

Write-Host "RustySnip instalado en: $InstallDir"
Write-Host 'Desinstala con: Configuración → Aplicaciones → RustySnip, o ejecutando uninstall.ps1 en esa carpeta.'
