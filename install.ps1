[CmdletBinding()]
param(
    [string]$Version,
    [string]$InstallDir,
    [switch]$Overwrite
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Stop-Install([string]$Message) {
    throw "ASTRIXA installer: $Message"
}

if (-not $Version) {
    if ($env:ASTRIXA_VERSION) {
        $Version = $env:ASTRIXA_VERSION
    } else {
        $Version = '0.2.0-dev'
    }
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$') {
    Stop-Install 'Version must be a semantic version without the leading v (for example 0.2.0-dev).'
}

if (-not $InstallDir) {
    if ($env:ASTRIXA_INSTALL_DIR) {
        $InstallDir = $env:ASTRIXA_INSTALL_DIR
    } elseif ($env:LOCALAPPDATA) {
        $InstallDir = Join-Path $env:LOCALAPPDATA 'Programs\ASTRIXA\bin'
    } else {
        Stop-Install 'LOCALAPPDATA is not set; pass -InstallDir for a user-owned installation directory.'
    }
}
if ($env:ASTRIXA_OVERWRITE -and $env:ASTRIXA_OVERWRITE -ne '0' -and $env:ASTRIXA_OVERWRITE -ne '1') {
    Stop-Install 'ASTRIXA_OVERWRITE must be 0 or 1.'
}
if ($env:ASTRIXA_OVERWRITE -eq '1') {
    $Overwrite = $true
}

$architecture = $env:PROCESSOR_ARCHITEW6432
if (-not $architecture) {
    $architecture = $env:PROCESSOR_ARCHITECTURE
}
if ($architecture -notin @('AMD64', 'x86_64')) {
    Stop-Install "Unsupported Windows architecture '$architecture'. Only Windows x86_64 is currently released."
}

$repository = 'Podamekalajagadeesh/astrixa-lang'
$archiveName = "astrixa-$Version-windows-x86_64.zip"
$releaseBaseUrl = $env:ASTRIXA_RELEASE_BASE_URL
if (-not $releaseBaseUrl) {
    $releaseBaseUrl = "https://github.com/$repository/releases/download/v$Version"
}
$releaseBaseUrl = $releaseBaseUrl.TrimEnd('/')
$destination = Join-Path $InstallDir 'astrixa.exe'
$temporaryRoot = Join-Path ([IO.Path]::GetTempPath()) ("astrixa-install-" + [guid]::NewGuid().ToString('N'))
$stagedExecutable = $null
$backupExecutable = $null

try {
    [void][IO.Directory]::CreateDirectory($InstallDir)
    $InstallDir = [IO.Path]::GetFullPath($InstallDir)
    $destination = Join-Path $InstallDir 'astrixa.exe'
    if (Test-Path -LiteralPath $destination -PathType Container) {
        Stop-Install "Installation destination '$destination' is a directory."
    }
    if (Test-Path -LiteralPath $destination) {
        $destinationItem = Get-Item -LiteralPath $destination -Force
        if ($destinationItem.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            Stop-Install "Installation destination '$destination' is a reparse point. Resolve it before installing."
        }
    }
    if ((Test-Path -LiteralPath $destination) -and -not $Overwrite) {
        Stop-Install "Refusing to overwrite '$destination'. Re-run with -Overwrite only if you intend to replace it."
    }

    [void][IO.Directory]::CreateDirectory($temporaryRoot)
    $archivePath = Join-Path $temporaryRoot $archiveName
    $checksumsPath = Join-Path $temporaryRoot 'SHA256SUMS'
    $manifestPath = Join-Path $temporaryRoot 'release-manifest.json'

    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    foreach ($asset in @('release-manifest.json', 'SHA256SUMS', $archiveName)) {
        $assetPath = Join-Path $temporaryRoot $asset
        try {
            Invoke-WebRequest -Uri "$releaseBaseUrl/$asset" -OutFile $assetPath -UseBasicParsing -TimeoutSec 90
        } catch {
            Stop-Install "Could not download '$asset'. Check the network and confirm release v$Version publishes this asset. $($_.Exception.Message)"
        }
        if (-not (Test-Path -LiteralPath $assetPath) -or (Get-Item -LiteralPath $assetPath).Length -eq 0) {
            Stop-Install "Downloaded '$asset' is empty or incomplete."
        }
    }

    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    if ($manifest.version -cne $Version) {
        Stop-Install "Release manifest version '$($manifest.version)' does not match requested version '$Version'."
    }
    $manifestEntries = @($manifest.archives | Where-Object {
        $_.filename -ceq $archiveName -and $_.platform -ceq 'windows' -and $_.architecture -ceq 'x86_64'
    })
    if ($manifestEntries.Count -ne 1 -or $manifestEntries[0].sha256 -notmatch '^[0-9a-fA-F]{64}$') {
        Stop-Install "Release manifest does not contain exactly one valid Windows x86_64 entry for '$archiveName'."
    }
    $manifestHash = $manifestEntries[0].sha256.ToLowerInvariant()

    $checksumEntries = @()
    foreach ($line in Get-Content -LiteralPath $checksumsPath) {
        if ($line -match '^([0-9a-fA-F]{64})  (.+)$') {
            $checksumEntries += [pscustomobject]@{
                Hash = $Matches[1].ToLowerInvariant()
                Filename = $Matches[2]
            }
        }
    }
    $checksumMatches = @($checksumEntries | Where-Object { $_.Filename -ceq $archiveName })
    if ($checksumMatches.Count -ne 1 -or $checksumMatches[0].Hash -cne $manifestHash) {
        Stop-Install "SHA256SUMS and release manifest do not agree on the checksum for '$archiveName'."
    }
    $actualHash = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -cne $manifestHash) {
        Stop-Install "SHA-256 mismatch for '$archiveName'; refusing to install."
    }

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($archivePath)
    try {
        $seen = [System.Collections.Generic.HashSet[string]]::new(
            [System.StringComparer]::OrdinalIgnoreCase
        )
        $exactMembers = [System.Collections.Generic.HashSet[string]]::new(
            [System.StringComparer]::Ordinal
        )
        foreach ($entry in $zip.Entries) {
            $memberName = $entry.FullName
            if ([string]::IsNullOrWhiteSpace($memberName) -or $memberName.Contains('\') -or
                $memberName.StartsWith('/') -or $memberName -match '^[A-Za-z]:' -or
                ($memberName.Split('/') -contains '..')) {
                Stop-Install "Archive contains unsafe member path '$memberName'."
            }
            if (-not $seen.Add($memberName)) {
                Stop-Install "Archive contains duplicate member path '$memberName'."
            }
            [void]$exactMembers.Add($memberName)
        }
        foreach ($required in @('astrixa.exe', 'README.md', 'LICENSE', 'docs/CLI_REFERENCE.md', 'docs/installation.md')) {
            if (-not $exactMembers.Contains($required)) {
                Stop-Install "Archive is missing required member '$required'."
            }
        }

        $executables = @($zip.Entries | Where-Object { $_.FullName -ceq 'astrixa.exe' })
        if ($executables.Count -ne 1 -or $executables[0].Length -eq 0) {
            Stop-Install "Archive does not contain exactly one non-empty astrixa.exe."
        }

        $stagedExecutable = Join-Path $InstallDir ('.astrixa.install.' + [guid]::NewGuid().ToString('N') + '.exe')
        $inputStream = $executables[0].Open()
        try {
            $outputStream = [IO.File]::Open($stagedExecutable, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
            try { $inputStream.CopyTo($outputStream) } finally { $outputStream.Dispose() }
        } finally {
            $inputStream.Dispose()
        }
    } finally {
        $zip.Dispose()
    }

    $versionOutput = (& $stagedExecutable --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $versionOutput -cne "astrixa $Version") {
        Stop-Install "Staged executable verification failed (reported '$versionOutput'); the existing installation was not changed."
    }

    if (Test-Path -LiteralPath $destination) {
        if (-not $Overwrite) {
            Stop-Install "Refusing to overwrite '$destination'. Re-run with -Overwrite only if you intend to replace it."
        }
        $backupExecutable = Join-Path $InstallDir ('.astrixa.backup.' + [guid]::NewGuid().ToString('N') + '.exe')
        [IO.File]::Replace($stagedExecutable, $destination, $backupExecutable)
    } else {
        [IO.File]::Move($stagedExecutable, $destination)
    }
    $stagedExecutable = $null

    $installedVersion = (& $destination --version 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0 -or $installedVersion -cne "astrixa $Version") {
        if ($backupExecutable -and (Test-Path -LiteralPath $backupExecutable)) {
            [IO.File]::Replace($backupExecutable, $destination, $null)
            $backupExecutable = $null
            Stop-Install "Installed executable verification failed; the previous installation was restored."
        }
        [IO.File]::Delete($destination)
        Stop-Install "Installed executable verification failed at '$destination'; the failed installation was removed."
    }

    Write-Host "Installed $installedVersion at $destination"
    if ($backupExecutable) {
        $backupToRemove = $backupExecutable
        $backupExecutable = $null
        try {
            Remove-Item -LiteralPath $backupToRemove -Force -ErrorAction Stop
        } catch {
            Write-Warning "Installation succeeded, but recovery copy '$backupToRemove' could not be removed."
        }
    }
    $pathEntries = @($env:Path -split ';' | ForEach-Object { $_.TrimEnd('\') })
    if ($pathEntries -notcontains $InstallDir.TrimEnd('\')) {
        Write-Host "Add this directory to your user PATH, then open a new terminal:"
        Write-Host "  $InstallDir"
    }
    $nodeCommand = Get-Command node -ErrorAction SilentlyContinue
    if (-not $nodeCommand) {
        Write-Host 'Note: Node.js 16 or newer is required for `astrixa run`; node was not found on PATH.'
    } else {
        try {
            $nodeVersion = (& node --version 2>&1 | Out-String).Trim()
        } catch {
            $nodeVersion = $null
        }
        if ($nodeVersion -match '^v?([0-9]+)\.') {
            if ([int]$Matches[1] -lt 16) {
                Write-Host "Warning: Node.js $nodeVersion detected; `astrixa run` requires version 16 or newer."
            }
        } else {
            Write-Host "Warning: could not determine Node.js version '$nodeVersion'; `astrixa run` requires version 16 or newer."
        }
    }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
} finally {
    if ($stagedExecutable -and (Test-Path -LiteralPath $stagedExecutable)) {
        try {
            Remove-Item -LiteralPath $stagedExecutable -Force -ErrorAction Stop
        } catch {
            Write-Warning "Could not remove temporary staged executable '$stagedExecutable'."
        }
    }
    if ($backupExecutable -and (Test-Path -LiteralPath $backupExecutable)) {
        try {
            if (Test-Path -LiteralPath $destination) {
                [IO.File]::Replace($backupExecutable, $destination, $null)
            } else {
                [IO.File]::Move($backupExecutable, $destination)
            }
            Write-Warning "Restored the previous executable at '$destination' after installation failed."
        } catch {
            Write-Warning "Could not restore the previous executable. Recovery copy remains at '$backupExecutable'."
        }
    }
    if (Test-Path -LiteralPath $temporaryRoot) {
        try {
            Remove-Item -LiteralPath $temporaryRoot -Recurse -Force -ErrorAction Stop
        } catch {
            Write-Warning "Could not remove installer temporary directory '$temporaryRoot'."
        }
    }
}
