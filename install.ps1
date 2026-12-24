# Installs Tai for one person on Windows, without administrator rights.
#   irm https://raw.githubusercontent.com/34534-sys/Tai/main/install.ps1 | iex
#   powershell -ExecutionPolicy Bypass -File install.ps1              install or upgrade
#   powershell -ExecutionPolicy Bypass -File install.ps1 -Rollback    go back to the version before
#   powershell -ExecutionPolicy Bypass -File install.ps1 -Uninstall   remove it; projects and data stay
# TAI_BIN_DIR   folder for the program (default %LOCALAPPDATA%\Programs\Tai)
# TAI_VERSION   version to download (default: the latest stable one)
param([switch]$Rollback, [switch]$Uninstall)
# A scope of its own, because "iex" runs this inside the terminal of the user.
& {
    param($here, $rollback, $uninstall)
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $site = if ($env:TAI_SITE) { $env:TAI_SITE } else { 'https://github.com/34534-sys/Tai/releases' }
    $bin = if ($env:TAI_BIN_DIR) { $env:TAI_BIN_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\Tai' }
    $dest = Join-Path $bin 'tai.exe'
    $before = Join-Path $bin 'tai.previous.exe'
    $new = Join-Path $bin 'tai.new.exe'
    $key = 'HKCU:\Environment'

    function Get-Version($file) { try { "$(& $file --version 2>$null)" } catch { '' } }
    # Only a program that says it is Tai is replaced or removed.
    function Test-Tai($file) { (Get-Version $file).StartsWith('Tai Core ') }
    function Get-Folders {
        @((Get-Item $key).GetValue('Path', '', 'DoNotExpandEnvironmentNames') -split ';' | Where-Object { $_ })
    }
    function Set-Folders($folders) {
        Set-ItemProperty $key -Name Path -Value ($folders -join ';') -Type ExpandString
        # Programs learn of the new PATH when any variable is set this way.
        [Environment]::SetEnvironmentVariable('TAI_PATH_CHANGED', '1', 'User')
        [Environment]::SetEnvironmentVariable('TAI_PATH_CHANGED', $null, 'User')
    }
    function Get-Package($work) {
        if (-not [Environment]::Is64BitOperatingSystem) { throw 'Tai needs a 64-bit Windows.' }
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072
        $version = $env:TAI_VERSION
        if (-not $version) {
            $page = (Invoke-WebRequest "$site/latest" -UseBasicParsing).BaseResponse
            $address = if ($page.ResponseUri) { $page.ResponseUri } else { $page.RequestMessage.RequestUri }
            $version = ("$address" -split '/v')[-1]
            if ($version -notmatch '^\d') { throw "Cannot find the latest version at $site/latest" }
        }
        $name = "tai-$version-windows-x86_64"
        $file = Join-Path $work "$name.zip"
        Write-Host "Downloading $name.zip"
        Invoke-WebRequest "$site/download/v$version/$name.zip" -OutFile $file -UseBasicParsing
        Invoke-WebRequest "$site/download/v$version/$name.zip.sha256" -OutFile "$file.sha256" -UseBasicParsing
        $wanted = ((Get-Content "$file.sha256" -Raw) -split '\s+')[0]
        if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $wanted) {
            throw "$name.zip does not match its SHA-256. Nothing was installed."
        }
        Expand-Archive $file $work
        Join-Path $work $name
    }

    if ($uninstall) {
        $found = @($dest, $before | Where-Object { Test-Path $_ })
        if (-not $found) { throw "There is no Tai in $bin" }
        foreach ($file in $found) {
            if (-not (Test-Tai $file)) { throw "$file is another program. Nothing was removed." }
        }
        Remove-Item $found
        if (-not (Get-ChildItem $bin)) { Remove-Item $bin }
        Set-Folders @(Get-Folders | Where-Object { $_ -ne $bin })
        Write-Host "Removed Tai from $bin. Your projects and data are untouched."
        return
    }
    if ($rollback) {
        if (-not (Test-Path $before) -or -not (Test-Tai $before)) { throw "There is no version before this one in $bin" }
        if ((Test-Path $dest) -and -not (Test-Tai $dest)) { throw "$dest is another program. Nothing was changed." }
        Move-Item $before $new -Force
        if (Test-Path $dest) { Move-Item $dest $before -Force }
        Move-Item $new $dest
        Write-Host "Now using $(Get-Version $dest)"
        return
    }

    $work = $null
    try {
        if ($here -and (Test-Path (Join-Path $here 'tai.exe'))) {
            $from = Join-Path $here 'tai.exe'
        } else {
            $work = Join-Path ([IO.Path]::GetTempPath()) "tai-$([guid]::NewGuid())"
            New-Item -ItemType Directory $work | Out-Null
            $from = Join-Path (Get-Package $work) 'tai.exe'
        }
        New-Item -ItemType Directory -Force $bin | Out-Null
        Copy-Item $from $new -Force
        $version = Get-Version $new
        if (-not $version) { throw 'This copy of Tai does not run on this computer.' }
        if ((Test-Path $dest) -and (Get-FileHash $new).Hash -eq (Get-FileHash $dest).Hash) {
            Write-Host "$version is already installed in $bin"
        } else {
            if (Test-Path $dest) {
                if (-not (Test-Tai $dest)) {
                    throw "$dest is another program. Nothing was changed. Choose another folder with TAI_BIN_DIR."
                }
                Write-Host "Keeping $(Get-Version $dest). To go back: install.ps1 -Rollback"
                Move-Item $dest $before -Force
            }
            Move-Item $new $dest
            Write-Host "Installed $version in $bin"
        }
    } finally {
        if (Test-Path $new) { Remove-Item $new }
        if ($work) { Remove-Item $work -Recurse -Force }
    }
    if ((Get-Folders) -notcontains $bin) { Set-Folders (@(Get-Folders) + $bin) }
    if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$env:Path;$bin" }
    $first = Get-Command tai -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($first -and $first.Source -ne $dest) {
        Write-Host "Another tai comes first in PATH: $($first.Source) ($(Get-Version $first.Source))"
    }
    Write-Host 'Open a new terminal and try: tai --version'
} $PSScriptRoot $Rollback $Uninstall
