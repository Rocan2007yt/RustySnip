<#
.SYNOPSIS
  Desinstala RustySnip (por usuario, sin administrador).
.DESCRIPTION
  Detiene el proceso si está en ejecución desde esta carpeta, quita el
  inicio automático y los accesos directos, borra la entrada de
  desinstalación y elimina la carpeta de instalación.
  Seguridad: solo borra carpetas cuyo nombre final sea "RustySnip".
#>
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\RustySnip')
)

$ErrorActionPreference = 'SilentlyContinue'

if ((Split-Path -Leaf $InstallDir) -ne 'RustySnip') {
    throw "Ruta de instalación rechazada (debe terminar en \RustySnip): $InstallDir"
}

# Detener el proceso si corre desde esta carpeta.
Get-Process -Name 'rustysnip' | Where-Object {
    $_.Path -and $_.Path.StartsWith($InstallDir)
} | Stop-Process -Force

# Inicio automático
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name 'RustySnip' -ErrorAction SilentlyContinue

# Accesos directos
$startMenuLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'RustySnip.lnk'
Remove-Item -LiteralPath $startMenuLink -Force -ErrorAction SilentlyContinue
$desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) 'RustySnip.lnk'
Remove-Item -LiteralPath $desktopLink -Force -ErrorAction SilentlyContinue

# Entrada de desinstalación
Remove-Item -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustySnip' -Recurse -Force -ErrorAction SilentlyContinue

# Archivos (con un respiro para que el proceso muera del todo en Windows)
Start-Sleep -Milliseconds 300
Remove-Item -LiteralPath $InstallDir -Recurse -Force -ErrorAction SilentlyContinue

Write-Host 'RustySnip desinstalado.'
