# Install the Azimuth CLI binary from GitHub Releases (Windows x64).
# Usage:
#   irm https://raw.githubusercontent.com/fabbyyyy/azimuth/main/scripts/install.ps1 | iex

$ErrorActionPreference = "Stop"

$Repo = if ($env:AZIMUTH_REPO) { $env:AZIMUTH_REPO } else { "fabbyyyy/azimuth" }
$InstallDir = if ($env:AZIMUTH_INSTALL_DIR) { $env:AZIMUTH_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Azimuth\bin" }

if ($env:AZIMUTH_VERSION) {
    $Version = $env:AZIMUTH_VERSION.TrimStart("v")
    $Tag = "v$Version"
} else {
    $Release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest"
    $Tag = $Release.tag_name
    $Version = $Tag.TrimStart("v")
}

$Archive = "azimuth-cli-$Version-windows-x64.zip"
$BaseUrl = "https://github.com/$Repo/releases/download/$Tag"

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("azimuth-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir | Out-Null

try {
    $ArchivePath = Join-Path $TmpDir $Archive
    $SumsPath = Join-Path $TmpDir "SHA256SUMS"

    Write-Host "Downloading $Archive ($Tag)..."
    Invoke-WebRequest -Uri "$BaseUrl/$Archive" -OutFile $ArchivePath
    Invoke-WebRequest -Uri "$BaseUrl/SHA256SUMS" -OutFile $SumsPath

    $ExpectedLine = Get-Content $SumsPath | Where-Object { $_ -match "\s$([regex]::Escape($Archive))$" } | Select-Object -First 1
    if (-not $ExpectedLine) {
        throw "Checksum entry for $Archive not found in SHA256SUMS"
    }
    $ExpectedHash = ($ExpectedLine -split "\s+")[0].ToLowerInvariant()
    $ActualHash = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($ActualHash -ne $ExpectedHash) {
        throw "Checksum mismatch for $Archive"
    }

    Expand-Archive -Path $ArchivePath -DestinationPath $TmpDir -Force
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null

    $BinSource = Join-Path $TmpDir "azimuth-cli-$Version-windows-x64\azimuth.exe"
    $BinTarget = Join-Path $InstallDir "azimuth.exe"
    Copy-Item -Path $BinSource -Destination $BinTarget -Force

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $UserPath) { $UserPath = "" }
    $Parts = $UserPath -split ";" | Where-Object { $_ -ne "" }
    if ($Parts -notcontains $InstallDir) {
        [Environment]::SetEnvironmentVariable("Path", (($Parts + $InstallDir) -join ";"), "User")
        Write-Host "Added $InstallDir to your user PATH (restart your terminal to apply)."
    }

    Write-Host "Installed azimuth $Version to $BinTarget"
} finally {
    Remove-Item -Path $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
