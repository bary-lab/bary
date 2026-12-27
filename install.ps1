# Bary one-command SHA-256 verified installer for Windows (x86_64)
# Usage:
#   irm https://raw.githubusercontent.com/bary-lab/bary/main/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/bary/main/install.ps1))) -Tier lite
#   .\install.ps1 -Tier all -Version v2.4.48 -InstallDir "$env:USERPROFILE\.local\bin"

param(
    [ValidateSet("lite", "standard", "bary", "pro", "all")]
    [string]$Tier = "bary",
    [string]$Version = $env:BARY_VERSION,
    [string]$InstallDir = $(if ($env:BARY_INSTALL_DIR) { $env:BARY_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".local\bin" })
)

$ErrorActionPreference = "Stop"
$Repo = "bary-lab/bary"
$Target = "windows-x86_64"

if ([Environment]::Is64BitOperatingSystem -eq $false) {
    throw "Unsupported Windows architecture: 64-bit x86_64 Windows is required."
}

if (-not $Version) {
    $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "bary-installer" }
    $Version = $release.tag_name
    if (-not $Version) {
        throw "Failed to resolve latest release tag from GitHub."
    }
}

$BaseUrl = "https://github.com/$Repo/releases/download/$Version"
$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("bary-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"
    $HasSums = $false
    try {
        Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath -UseBasicParsing
        $HasSums = $true
    } catch {
        Write-Warning "SHA256SUMS.txt not available for $Version; skipping checksum verification."
    }

    function Install-BaryBinary([string]$BinName) {
        $Archive = "$BinName-$Target.zip"
        $ArchivePath = Join-Path $TmpDir $Archive
        Write-Host "Installing $BinName $Version ($Target)..."
        Invoke-WebRequest -Uri "$BaseUrl/$Archive" -OutFile $ArchivePath -UseBasicParsing

        if ($HasSums) {
            $Expected = $null
            foreach ($line in Get-Content $SumsPath) {
                $parts = ($line.Trim() -split '\s+')
                if ($parts.Length -ge 2) {
                    $fname = $parts[1].TrimStart('*')
                    if ($fname -eq $Archive) {
                        $Expected = $parts[0].ToLowerInvariant()
                        break
                    }
                }
            }
            if ($Expected) {
                $Actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
                if ($Actual -ne $Expected) {
                    throw "SHA-256 mismatch for $Archive (expected $Expected, actual $Actual)."
                }
                Write-Host "SHA-256 verified: $Actual"
            }
        }

        $ExtractDir = Join-Path $TmpDir ("extracted-" + $BinName)
        Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force

        $BinSrc = Join-Path $ExtractDir "$BinName.exe"
        if (-not (Test-Path $BinSrc)) {
            $found = Get-ChildItem -Path $ExtractDir -Filter "$BinName.exe" -Recurse | Select-Object -First 1
            if (-not $found) {
                throw "Extracted binary $BinName.exe not found in $Archive."
            }
            $BinSrc = $found.FullName
        }

        New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
        $BinDst = Join-Path $InstallDir "$BinName.exe"
        Copy-Item -Path $BinSrc -Destination $BinDst -Force
        Write-Host "Installed $BinName -> $BinDst"
        & $BinDst --version
    }

    switch ($Tier) {
        "lite"     { Install-BaryBinary "bary-lite" }
        "standard" { Install-BaryBinary "bary" }
        "bary"     { Install-BaryBinary "bary" }
        "pro"      { Install-BaryBinary "bary-pro" }
        "all" {
            Install-BaryBinary "bary-lite"
            Install-BaryBinary "bary"
            Install-BaryBinary "bary-pro"
        }
    }

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not ($userPath -split ';' | Where-Object { $_ -eq $InstallDir })) {
        Write-Host ""
        Write-Host "Note: add $InstallDir to your PATH:"
        Write-Host "  [Environment]::SetEnvironmentVariable('Path', `$env:Path + ';$InstallDir', 'User')"
    }

    Write-Host ""
    Write-Host "Claude Code MCP one-liner (< 720 tokens slim mode):"
    Write-Host "  claude mcp add bary -- `"$InstallDir\bary.exe`" mcp"
} finally {
    if (Test-Path $TmpDir) {
        Remove-Item -Recurse -Force $TmpDir
    }
}
