<#
.SYNOPSIS
Muvrix Windows installer.

.DESCRIPTION
Downloads the latest (or pinned) Muvrix Windows portable release archive from
GitHub Releases, verifies its SHA-256 checksum against SHA256SUMS, extracts it
to %LOCALAPPDATA%\Programs\Muvrix, adds it to the user PATH, and creates a
Start Menu shortcut. User data under %APPDATA%\muvrix is preserved on uninstall.

.EXAMPLE
irm https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.ps1 | iex

.EXAMPLE
curl.exe -fsSL https://raw.githubusercontent.com/RobinMillford/Muvrix/main/install.ps1 -o install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1
#>
param(
    [string]$Release = "",
    [string]$FromLocal = "",
    [switch]$Uninstall,
    [switch]$DryRun,
    [switch]$Yes,
    [switch]$Help
)

$ErrorActionPreference = "Stop"

$Repo = "RobinMillford/Muvrix"
$InstallerVersion = "0.1.2"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Muvrix"
$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$ShortcutPath = Join-Path $StartMenuDir "Muvrix.lnk"

if ($Help) {
    Write-Host @"
Muvrix Windows installer $InstallerVersion

Usage:
  irm https://raw.githubusercontent.com/$Repo/main/install.ps1 | iex
  powershell -ExecutionPolicy Bypass -File install.ps1 [OPTIONS]

Options:
  -Release <ver>     Install a specific release version (e.g. 0.1.2)
  -FromLocal <path>  Install from a local .zip or release directory
  -Uninstall         Remove installed Muvrix files (preserves user data)
  -DryRun            Print actions without modifying the system
  -Yes               Install even if SHA256SUMS is missing (not recommended)
  -Help              Show this help
"@
    exit 0
}

if ($Uninstall) {
    if ($DryRun) {
        Write-Host "[dry-run] Would remove $InstallDir and $ShortcutPath"
        exit 0
    }
    if (Test-Path $ShortcutPath) {
        Remove-Item -Force $ShortcutPath
    }
    if (Test-Path $InstallDir) {
        Remove-Item -Recurse -Force $InstallDir
    }
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($UserPath) {
        $Filtered = ($UserPath -split ';' | Where-Object { $_ -and ($_ -ne $InstallDir) }) -join ';'
        [Environment]::SetEnvironmentVariable("Path", $Filtered, "User")
    }
    Write-Host "Uninstalled Muvrix from $InstallDir (user data preserved)."
    exit 0
}

function Verify-Checksum {
    param([string]$SumsFile, [string]$ArtifactFile)
    $BaseName = Split-Path -Leaf $ArtifactFile
    $Line = Get-Content $SumsFile | Where-Object { $_ -match ("\s+" + [regex]::Escape($BaseName) + "$") } | Select-Object -First 1
    if (-not $Line) {
        throw "SHA256SUMS does not list $BaseName -- refusing to install."
    }
    $Expected = ($Line -split '\s+')[0].ToLowerInvariant()
    $Actual = (Get-FileHash -Path $ArtifactFile -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Actual -ne $Expected) {
        throw "Checksum verification FAILED for $BaseName (expected $Expected, got $Actual)."
    }
    Write-Host "Checksum verified ($BaseName)."
}

$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) ("muvrix-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TempDir | Out-Null

try {
    $ZipPath = ""

    if ($FromLocal) {
        if (-not (Test-Path $FromLocal)) {
            throw "-FromLocal path does not exist: $FromLocal"
        }
        if ((Get-Item $FromLocal).PSIsContainer) {
            $Found = Get-ChildItem -Path $FromLocal -Filter "*windows*.zip" -Recurse | Select-Object -First 1
            if (-not $Found) {
                throw "No Windows .zip archive found under $FromLocal"
            }
            $ZipPath = $Found.FullName
            $LocalSums = Join-Path $Found.DirectoryName "SHA256SUMS"
            if ((Test-Path $LocalSums) -and (-not $DryRun)) {
                Verify-Checksum -SumsFile $LocalSums -ArtifactFile $ZipPath
            }
        } else {
            $ZipPath = (Resolve-Path $FromLocal).Path
        }
    } else {
        if ($Release) {
            $VerClean = $Release.TrimStart('v')
            $Tag = "v$VerClean"
            $BaseUrl = "https://github.com/$Repo/releases/download/$Tag"
        } else {
            $VerClean = $InstallerVersion
            $Tag = "latest"
            $BaseUrl = "https://github.com/$Repo/releases/latest/download"
        }

        $FallbackName = "muvrix-$VerClean-windows-x86_64.zip"
        $SumsPath = Join-Path $TempDir "SHA256SUMS"

        if ($DryRun) {
            Write-Host "[dry-run] Would download SHA256SUMS from $BaseUrl/SHA256SUMS"
            Write-Host "[dry-run] Would download $FallbackName ($Tag) from $BaseUrl/$FallbackName"
            Write-Host "[dry-run] Would extract to $InstallDir and create Start Menu shortcut"
            exit 0
        }

        $HaveSums = $false
        try {
            Write-Host "Downloading SHA256SUMS ($Tag)..."
            Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS" -OutFile $SumsPath -UseBasicParsing
            $HaveSums = $true
        } catch {
            if (-not $Yes) {
                throw "Could not download SHA256SUMS from $BaseUrl. The release '$Tag' may not be published yet."
            }
            Write-Warning "SHA256SUMS unavailable; continuing without verification (-Yes)."
        }

        $ArtifactName = $FallbackName
        if ($HaveSums) {
            $MatchLine = Get-Content $SumsPath | Where-Object { $_ -match 'muvrix-.*-windows-x86_64\.zip$' } | Select-Object -First 1
            if ($MatchLine) {
                $ArtifactName = ($MatchLine -split '\s+')[1]
            }
        }

        $ZipPath = Join-Path $TempDir $ArtifactName
        Write-Host "Downloading $ArtifactName ($Tag)..."
        Invoke-WebRequest -Uri "$BaseUrl/$ArtifactName" -OutFile $ZipPath -UseBasicParsing

        if ($HaveSums) {
            Verify-Checksum -SumsFile $SumsPath -ArtifactFile $ZipPath
        }
    }

    if ($DryRun) {
        Write-Host "[dry-run] Would extract $ZipPath to $InstallDir"
        exit 0
    }

    if (Test-Path $InstallDir) {
        Remove-Item -Recurse -Force $InstallDir
    }
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Expand-Archive -Path $ZipPath -DestinationPath $InstallDir -Force

    $ExePath = Join-Path $InstallDir "muvrix.exe"
    if (-not (Test-Path $ExePath)) {
        throw "Installation finished but muvrix.exe was not found in $InstallDir"
    }

    # Add to User PATH if absent
    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $Segments = @()
    if ($UserPath) { $Segments = $UserPath -split ';' | Where-Object { $_ } }
    if ($Segments -notcontains $InstallDir) {
        $NewPath = (($Segments + $InstallDir) -join ';')
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    }

    # Create Start Menu shortcut
    if (Test-Path $StartMenuDir) {
        $Wsh = New-Object -ComObject WScript.Shell
        $Shortcut = $Wsh.CreateShortcut($ShortcutPath)
        $Shortcut.TargetPath = $ExePath
        $Shortcut.WorkingDirectory = $InstallDir
        $IconPath = Join-Path $InstallDir "muvrix.ico"
        if (Test-Path $IconPath) {
            $Shortcut.IconLocation = $IconPath
        }
        $Shortcut.Save()
    }

    Write-Host "Installed Muvrix to $InstallDir"
    Write-Host "Launch from Start Menu or run: $ExePath"
} finally {
    if (Test-Path $TempDir) {
        Remove-Item -Recurse -Force $TempDir -ErrorAction SilentlyContinue
    }
}
