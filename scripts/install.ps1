# Installs Orchestration Stage (CLAP or VST3) for all users on Windows. Run from an elevated
# PowerShell, since the plug-in folders are under Program Files.
#
#   install.ps1 -Format clap|vst3 [-Source vX.Y.Z | path\to\OrchestrationStage-windows-<format>.zip]
#
# Without -Source the latest release is downloaded. Messages stay ASCII because Windows
# PowerShell 5.1 reads a script without a BOM in the system code page.

param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('clap', 'vst3')]
    [string]$Format,
    [string]$Source = 'latest'
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Repo = 'asatake/audio-orchestration-clap'
$Name = 'OrchestrationStage'

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this from PowerShell started with "Run as administrator".'
}

# Studio Pro scans the system-wide folders by default; the per-user ones are not documented
# as scanned.
$folder = @{ clap = 'CLAP'; vst3 = 'VST3' }[$Format]
$destDir = Join-Path $env:CommonProgramFiles $folder
$dest = Join-Path $destDir "$Name.$Format"
$asset = "$Name-windows-$Format.zip"

$tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    if (Test-Path -LiteralPath $Source -PathType Leaf) {
        $zip = $Source
    } else {
        if ($Source -eq 'latest') {
            $url = "https://github.com/$Repo/releases/latest/download/$asset"
        } elseif ($Source -like 'v*') {
            $url = "https://github.com/$Repo/releases/download/$Source/$asset"
        } else {
            throw "-Source must be 'latest', a tag such as v0.1.0, or a path to $asset."
        }
        $zip = Join-Path $tmp $asset
        Write-Host "Downloading $url"
        Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
    }

    $extracted = Join-Path $tmp 'x'
    Expand-Archive -LiteralPath $zip -DestinationPath $extracted
    $plugin = Join-Path $extracted "$Name-windows-$Format\$Name.$Format"
    if (-not (Test-Path -LiteralPath $plugin)) {
        throw "$Name.$Format not found in $zip"
    }

    New-Item -ItemType Directory -Force -Path $destDir | Out-Null
    if (Test-Path -LiteralPath $dest) {
        Remove-Item -LiteralPath $dest -Recurse -Force
    }
    Move-Item -LiteralPath $plugin -Destination $dest
    # A zip downloaded in a browser marks every extracted file as coming from the internet.
    # On a file (CLAP) Get-ChildItem returns the file itself.
    Get-ChildItem -LiteralPath $dest -Recurse -Force -File | Unblock-File

    Write-Host "Installed $dest"
    Write-Host 'Restart your DAW to load it.'
} finally {
    Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
