# SPDX-License-Identifier: GPL-3.0-or-later
#Requires -Version 5.1
[CmdletBinding()]
param(
    [string] $Version = 'latest',
    [string] $Name,
    [ValidatePattern('^[a-z0-9][a-z0-9-]{0,31}$')] [string] $Id = 'library',
    [ValidatePattern('^[a-zA-Z0-9_.-]{1,64}$')] [string] $Login = 'admin',
    [string] $Listen = '127.0.0.1:7390',
    [switch] $Plan,
    [switch] $NoLaunch,
    [switch] $OpenFirewall,
    [string] $DownloadOnly
)
# Windows PowerShell 5.1 on older Windows and Windows Server still offers
# SSL 3 and TLS 1.0 by default, and GitHub accepts only TLS 1.2 or later.
# This is the first statement after param(), which PowerShell requires first.
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
& {
param($InstallerParameters)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$script:OpenPanel = $null
$script:OpenTray = $null
function Test-ElzevirVersion([string] $Version) {
    if ($Version.Length -gt 40 -or $Version -cnotmatch '\Av(0|[1-9][0-9]{0,9})\.(0|[1-9][0-9]{0,9})\.(0|[1-9][0-9]{0,9})(?:-(?<preview>[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?\z') { return $false }
    return $Matches['preview'] -cnotmatch '(^|\.)0[0-9]+(\.|$)'
}
function Get-ElzevirChecksum([string] $Checksums, [string] $Name) {
    $found = @()
    foreach ($line in ($Checksums -split '\r?\n')) {
        $parts = $line.Trim() -split '\s+', 3
        if ($parts.Count -ge 2 -and $parts[1].TrimStart('*') -ceq $Name) {
            if ($parts.Count -ne 2 -or $parts[0] -cnotmatch '^[0-9a-fA-F]{64}$') { throw 'Invalid official package checksum' }
            $found += $parts[0].ToLowerInvariant()
        }
    }
    if ($found.Count -ne 1) { throw 'Official package checksum absent or duplicated' }
    return $found[0]
}
function Get-ElzevirResponse([uri] $Uri, [switch] $Head) {
    $current = $Uri
    for ($redirect=0; $redirect -le 5; $redirect++) {
        if (-not $current.IsAbsoluteUri -or $current.Scheme -cne 'https' -or $current.UserInfo) { throw 'Downloads require HTTPS without embedded credentials' }
        $request = [Net.WebRequest]::Create($current)
        $request.AllowAutoRedirect = $false
        $request.Timeout = 60000
        $request.ReadWriteTimeout = 60000
        $request.UserAgent = 'Elzevir-Installer'
        $request.Method = if ($Head) { 'HEAD' } else { 'GET' }
        try { $response = $request.GetResponse() } catch { throw 'Official release request failed' }
        $status = [int]$response.StatusCode
        if ($status -in @(301,302,303,307,308)) {
            $location = $response.Headers['Location']
            $response.Dispose()
            if (-not $location) { throw 'Release redirect has no destination' }
            $current = New-Object Uri($current, $location)
            continue
        }
        if ($status -ne 200) { $response.Dispose(); throw 'Unexpected release response' }
        return $response
    }
    throw 'Too many release redirects'
}
function Get-ElzevirLatest([string] $Repository) {
    $response = Get-ElzevirResponse -Uri "$Repository/releases/latest" -Head
    try { $resolved = $response.ResponseUri.AbsoluteUri } finally { $response.Dispose() }
    $prefix = "$Repository/releases/tag/"
    if ($resolved.StartsWith($prefix, [StringComparison]::Ordinal)) {
        $tag = $resolved.Substring($prefix.Length)
    } elseif ($resolved -ceq "$Repository/releases") {
        # No stable release yet: /latest skips pre-releases, so ask the API for
        # the newest published one instead of pinning an old tag. Tags outside
        # SemVer, such as the test build's dev-build, are skipped.
        $api = $Repository.Replace('https://github.com/', 'https://api.github.com/repos/')
        $listing = Get-ElzevirResponse -Uri "$api/releases?per_page=10"
        try {
            if ($listing.ContentLength -gt 1048576) { throw 'Release listing exceeds size limit' }
            $reader = New-Object IO.StreamReader($listing.GetResponseStream())
            try { $json = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
        } finally { $listing.Dispose() }
        # Windows PowerShell 5.1 emits a JSON array as one object; enumerate it.
        $newest = @($json | ForEach-Object { $_ }) |
            Where-Object { -not $_.draft -and (Test-ElzevirVersion ([string]$_.tag_name)) } |
            Select-Object -First 1
        if (-not $newest) { throw 'No published release; pass -Version vX.Y.Z' }
        $tag = [string]$newest.tag_name
    } else {
        throw 'Cannot resolve an official release'
    }
    if (-not (Test-ElzevirVersion $tag)) { throw 'Invalid official release tag' }
    return $tag
}
function Save-ElzevirDownload([uri] $Uri, [string] $Output, [long] $Limit) {
    if ($Limit -le 0 -or $Limit -gt 536870912) { throw 'Invalid download size limit' }
    $response = Get-ElzevirResponse $Uri
    $input = $null
    $target = $null
    $created = $false
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    try {
        if ($response.ContentLength -gt $Limit) { throw 'Release download exceeds size limit' }
        $input = $response.GetResponseStream()
        $target = [IO.File]::Open($Output, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        $created = $true
        $buffer = New-Object byte[] 65536
        [long] $total = 0
        while (($read = $input.Read($buffer, 0, $buffer.Length)) -gt 0) {
            if ($deadline.Elapsed.TotalSeconds -gt 900) { throw 'Release download timed out' }
            $total += $read
            if ($total -gt $Limit) { throw 'Release download exceeds size limit' }
            $target.Write($buffer, 0, $read)
        }
        if ($response.ContentLength -ge 0 -and $total -ne $response.ContentLength) { throw 'Truncated release download' }
        $target.Flush($true)
    } catch {
        if ($target) { $target.Dispose(); $target = $null }
        if ($created) { [IO.File]::Delete($Output) }
        throw
    } finally {
        if ($target) { $target.Dispose() }
        if ($input) { $input.Dispose() }
        $response.Dispose()
    }
}
function Expand-ElzevirPackage([string] $Package, [string] $Output) {
    if ((Get-Item -LiteralPath $Package).Length -gt 536870912) { throw 'Package exceeds size limit' }
    $directory = [IO.File]::OpenRead($Package)
    try {
        if ($directory.Length -lt 22) { throw 'Truncated ZIP directory' }
        $null = $directory.Seek(-22, [IO.SeekOrigin]::End)
        $end = New-Object byte[] 22
        if ($directory.Read($end,0,22) -ne 22 -or [BitConverter]::ToUInt32($end,0) -ne 0x06054B50) { throw 'Invalid ZIP directory' }
        if ([BitConverter]::ToUInt32($end,4) -ne 0 -or [BitConverter]::ToUInt16($end,8) -ne 3 -or [BitConverter]::ToUInt16($end,10) -ne 3 -or [BitConverter]::ToUInt16($end,20) -ne 0) { throw 'Unsupported ZIP directory or entry count' }
        [long] $centralEnd = [long][BitConverter]::ToUInt32($end,12) + [long][BitConverter]::ToUInt32($end,16)
        if ($centralEnd -gt $directory.Length - 22) { throw 'Invalid ZIP directory bounds' }
    } finally { $directory.Dispose() }
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($Package)
    try {
        if ($zip.Entries.Count -ne 3) { throw 'Unexpected package entry count' }
        $seen = @{}
        foreach ($entry in $zip.Entries) {
            if ($entry.FullName -cnotin @('elzevir.exe', 'README.md', 'LICENSE') -or $seen.ContainsKey($entry.FullName)) { throw 'Unexpected or duplicate package entry' }
            if (($entry.ExternalAttributes -band 0xF0000000) -eq 0xA0000000) { throw 'Package symlinks are refused' }
            if ($entry.Length -gt 536870912 -or $entry.Length -eq 0) { throw 'Invalid package entry size' }
            $seen[$entry.FullName] = $true
            $destination = Join-Path $Output $entry.FullName
            $input = $entry.Open()
            $target = [IO.File]::Open($destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
            try {
                $buffer = New-Object byte[] 65536
                [long] $total = 0
                while (($read = $input.Read($buffer, 0, $buffer.Length)) -gt 0) {
                    $total += $read
                    if ($total -gt $entry.Length) { throw 'Package entry exceeds declared size' }
                    $target.Write($buffer, 0, $read)
                }
                if ($total -ne $entry.Length) { throw 'Truncated package entry' }
                $target.Flush($true)
            } finally { $target.Dispose(); $input.Dispose() }
        }
    } finally { $zip.Dispose() }
}
function Invoke-ElzevirNative([string] $Program, [string[]] $Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw 'Native Elzevir operation failed; configuration and data were preserved' }
}
function Test-ElzevirCommand([string] $Program, [string] $Command) {
    # Windows PowerShell 5.1 treats redirected native stderr as an error record.
    # An older binary prints usage to stderr for an unsupported subcommand.
    $ErrorActionPreference = 'Continue'
    & $Program $Command --help *> $null
    return ($LASTEXITCODE -eq 0)
}
function Set-ElzevirPrivateDirectory([string] $Path, [switch] $ForUser) {
    $grants = @('*S-1-5-18:(OI)(CI)F', '*S-1-5-32-544:(OI)(CI)F')
    if ($ForUser) {
        $userSid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
        $grants += "*${userSid}:(OI)(CI)F"
    }
    & "$env:SystemRoot\System32\icacls.exe" $Path '/inheritance:r' '/grant:r' @grants | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot protect installation directory' }
}
function New-ElzevirShortcut([string] $Folder, [string] $Target, [string] $Arguments, [string] $Name = 'Elzevir', [int] $WindowStyle = 1) {
    # Shortcuts are a convenience; the installation stands without them.
    try {
        if (-not (Test-Path -LiteralPath $Folder -PathType Container)) { return $false }
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut((Join-Path $Folder ($Name + '.lnk')))
        $shortcut.TargetPath = $Target
        $shortcut.Arguments = $Arguments
        $shortcut.WorkingDirectory = Split-Path -Parent $Target
        $shortcut.Description = 'Elzevir'
        $shortcut.WindowStyle = $WindowStyle
        $shortcut.Save()
        return $true
    } catch {
        return $false
    }
}
function Install-ElzevirForUser([string] $Payload, [string] $BinDirectory, [string] $Data, [string] $Version, [string] $Tray) {
    $source = Join-Path $Payload 'elzevir.exe'
    $reported = Invoke-ElzevirNative $source @('--version')
    if ($reported -cne "elzevir $($Version.Substring(1))") { throw 'Package version mismatch' }
    Invoke-ElzevirNative $source @('panel','--help') | Out-Null
    $destination = Join-Path $BinDirectory 'elzevir.exe'
    $null = [IO.Directory]::CreateDirectory($BinDirectory)
    $null = [IO.Directory]::CreateDirectory($Data)
    $staged = Join-Path $BinDirectory ('.elzevir-install-' + [Guid]::NewGuid().ToString('N') + '.exe')
    [IO.File]::Copy($source, $staged)
    try {
        if (Test-Path -LiteralPath $destination) {
            $existing = Get-Item -LiteralPath $destination
            if ($existing.PSIsContainer -or ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Binary destination must be a regular file' }
            [IO.File]::Replace($staged, $destination, [NullString]::Value)
        } else {
            [IO.File]::Move($staged, $destination)
        }
    } finally {
        [IO.File]::Delete($staged)
    }
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -notcontains $BinDirectory) {
        $userPath = if ($userPath) { "$BinDirectory;$userPath" } else { $BinDirectory }
        [Environment]::SetEnvironmentVariable('Path', $userPath, 'User')
    }
    if (($env:Path -split ';' | Select-Object -First 1) -ne $BinDirectory) {
        $env:Path = "$BinDirectory;$env:Path"
    }
    Invoke-ElzevirNative $destination @('--version')
    Invoke-ElzevirNative $destination @('panel','--help') | Out-Null
    Write-Output "Installed: $destination"
    Write-Output "Data: $Data"
    Write-Output 'Other terminals opened before this installation need to be reopened to find elzevir.'
    if (Test-ElzevirCommand $destination start) {
        $menu = New-ElzevirShortcut ([Environment]::GetFolderPath('Programs')) $destination 'start'
        $desktop = New-ElzevirShortcut ([Environment]::GetFolderPath('Desktop')) $destination 'start'
        if ($menu -or $desktop) { Write-Output 'Elzevir is in the Start menu and on the desktop.' }
        # A right click on a backup opens it. Other .zst files keep their program.
        if (Test-ElzevirCommand $destination open) {
            try {
                Invoke-ElzevirNative $destination @('desktop','install') | Out-Null
                Write-Output 'Right-click a backup (.elzevir.zst) to open it in Elzevir.'
            } catch {
                Write-Output 'Backups can be opened from the panel.'
            }
        }
        # The server starts at sign-in: through the tray icon, which starts it and
        # opens no console, or else directly, with its short-lived console minimized.
        $startup = [Environment]::GetFolderPath('Startup')
        $trayDestination = Join-Path $BinDirectory 'elzevir-tray.exe'
        if ($Tray) {
            try { Copy-Item -LiteralPath $Tray -Destination $trayDestination -Force } catch { $Tray = $null }
        }
        if ($Tray -and (New-ElzevirShortcut $startup $trayDestination '' 'Elzevir (server)')) {
            Write-Output 'The Elzevir server and its notification-area icon start when you sign in.'
            $script:OpenTray = $trayDestination
        } else {
            if ((Test-ElzevirCommand $destination background) -and (New-ElzevirShortcut $startup $destination 'background' 'Elzevir (server)' 7)) {
                Write-Output 'The Elzevir server starts when you sign in.'
            }
        }
        $global:LASTEXITCODE = 0
        Write-Output ''
        Write-Output 'To open the panel later:'
        Write-Output '    elzevir'
        Write-Output 'The first start asks for the library name and the administrator password,'
        Write-Output 'then serves the catalog and opens the panel, which shows its address.'
        $script:OpenPanel = $destination
    } else {
        $config = Join-Path $Data 'elzevir.toml'
        Write-Output ''
        Write-Output 'This release has no start command. Next steps:'
        Write-Output "    elzevir init --name 'My library' --data-dir '$(Join-Path $Data 'institution')' --config '$config'"
        Write-Output "    elzevir serve --config '$config'"
        $global:LASTEXITCODE = 0
    }
}
function Grant-ElzevirServiceAccess([string] $InstallRoot, [string] $InstitutionRoot, [string] $Data, [string] $Service) {
    $account = 'NT SERVICE\' + $Service
    foreach ($path in @($InstallRoot,$InstitutionRoot)) {
        & "$env:SystemRoot\System32\icacls.exe" $path '/grant' ($account + ':(OI)(CI)RX') | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Cannot grant service executable/configuration access' }
    }
    & "$env:SystemRoot\System32\icacls.exe" $Data '/grant' ($account + ':(OI)(CI)M') '/T' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant service data access' }
}

if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw 'This installer requires Windows' }
$os = [Environment]::OSVersion.Version
if ($os.Major -lt 10 -or $os.Build -lt 17763) { throw 'Windows 10 (1809+) or Server 2019+ is required' }
$architecture = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
switch ($architecture) {
    'AMD64' { $target = 'x86_64-pc-windows-msvc' }
    'ARM64' { $target = 'aarch64-pc-windows-msvc' }
    default { throw 'A 64-bit x64 or ARM64 operating system is required' }
}
if ($Id.EndsWith('-')) { throw 'Invalid institution identifier' }
if ($Version -cne 'latest' -and -not (Test-ElzevirVersion $Version)) { throw 'Version must be latest or a SemVer tag' }
$managed = [bool]($InstallerParameters.Keys | Where-Object { $_ -in @('Name','Id','Login','Listen','OpenFirewall') })
if ($managed) {
    $programFiles = if ($env:ProgramW6432) { $env:ProgramW6432 } else { $env:ProgramFiles }
    $installRoot = Join-Path $programFiles $(if ($Id -ceq 'library') { 'Elzevir' } else { 'Elzevir-' + $Id })
    $institutionRoot = Join-Path (Join-Path $env:ProgramData 'Elzevir') $Id
    $config = Join-Path $institutionRoot 'server.toml'
    $data = Join-Path $institutionRoot 'data'
    $service = if ($Id -ceq 'library') { 'elzevir' } else { 'elzevir-' + $Id }
} else {
    $installRoot = Join-Path $env:LOCALAPPDATA 'Programs\Elzevir\bin'
    $data = Join-Path $env:LOCALAPPDATA 'Elzevir\data'
    $config = $null
    $service = $null
}
$binary = Join-Path $installRoot 'elzevir.exe'
if ($Plan) {
    [ordered]@{ target=$target; version=$Version; binary=$binary; config=$config; data=$data; service=$service; firewall=[bool]$OpenFirewall } | ConvertTo-Json -Compress
    return
}
if ($managed -and -not $DownloadOnly) {
    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run PowerShell as Administrator' }
    foreach ($path in @($installRoot,$institutionRoot,$config,$data,$binary)) {
        if ((Test-Path -LiteralPath $path) -and ((Get-Item -LiteralPath $path).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Installation paths must not be links or junctions' }
    }
    if (Test-Path -LiteralPath $config) {
        if (-not (Test-Path -LiteralPath $binary -PathType Leaf) -or -not (Test-Path -LiteralPath (Join-Path $data 'elzevir.db') -PathType Leaf)) { throw 'Existing installation is incomplete; inspect it before retrying' }
    } elseif (-not $Name -or (Test-Path -LiteralPath $data)) { throw 'First installation requires -Name and a new data directory' }
    if (-not (Test-Path -LiteralPath $config) -and (Test-Path -LiteralPath $binary)) { throw 'Existing executable without matching configuration was preserved' }
}
$repository = 'https://github.com/PauloFBaldiFH/Elzevir'
if ($Version -ceq 'latest') {
    $Version = Get-ElzevirLatest $repository
}
$temporary = Join-Path ([IO.Path]::GetTempPath()) ('elzevir-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temporary | Out-Null
try {
    Set-ElzevirPrivateDirectory $temporary -ForUser
    $packageName = if (-not $managed -and $target -ceq 'x86_64-pc-windows-msvc') { 'elzevir-windows-x86_64.zip' } else { "elzevir-$Version-$target.zip" }
    $package = Join-Path $temporary $packageName
    $sumsPath = Join-Path $temporary 'SHA256SUMS'
    $base = "$repository/releases/download/$Version"
    Save-ElzevirDownload "$base/SHA256SUMS" $sumsPath 65536
    if ((Get-Item -LiteralPath $sumsPath).Length -gt 65536) { throw 'Checksum document exceeds limit' }
    $expected = Get-ElzevirChecksum ([IO.File]::ReadAllText($sumsPath)) $packageName
    Save-ElzevirDownload "$base/$packageName" $package 536870912
    if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant() -cne $expected) { throw 'Package checksum mismatch; nothing was installed' }
    $payload = Join-Path $temporary 'payload'
    New-Item -ItemType Directory -Path $payload | Out-Null
    Expand-ElzevirPackage $package $payload
    # elzevir-tray.exe is a separate asset; releases before it have none.
    $tray = $null
    $trayName = "elzevir-tray-$Version-$target.exe"
    if (-not $managed -and -not $DownloadOnly -and ([IO.File]::ReadAllText($sumsPath) -split '\s+') -ccontains $trayName) {
        $trayExpected = Get-ElzevirChecksum ([IO.File]::ReadAllText($sumsPath)) $trayName
        $tray = Join-Path $payload 'elzevir-tray.exe'
        Save-ElzevirDownload "$base/$trayName" $tray 16777216
        if ((Get-FileHash -LiteralPath $tray -Algorithm SHA256).Hash.ToLowerInvariant() -cne $trayExpected) { throw 'Tray launcher checksum mismatch; nothing was installed' }
    }
    if ($DownloadOnly) {
        if (Test-Path -LiteralPath $DownloadOnly) { throw 'Download destination must be new' }
        New-Item -ItemType Directory -Path $DownloadOnly | Out-Null
        Set-ElzevirPrivateDirectory $DownloadOnly -ForUser
        Copy-Item -LiteralPath (Join-Path $payload 'elzevir.exe'),(Join-Path $payload 'README.md'),(Join-Path $payload 'LICENSE') -Destination $DownloadOnly
        Write-Output "Verified package saved to $DownloadOnly"
        return
    }
    if (-not $managed) {
        Install-ElzevirForUser $payload $installRoot $data $Version $tray
        # The download is not needed while the panel runs.
        Remove-Item -LiteralPath $temporary -Recurse -Force
        if ($script:OpenTray -and -not $NoLaunch) {
            # The icon is a convenience; the panel opens without it.
            try { Start-Process -FilePath $script:OpenTray } catch { Write-Output 'The notification-area icon appears at the next sign-in.' }
        }
        if ($script:OpenPanel -and -not $NoLaunch -and [Environment]::UserInteractive -and -not [Console]::IsInputRedirected) {
            Write-Output 'Opening the panel now.'
            & $script:OpenPanel start
        }
        return
    }
    if (Test-Path -LiteralPath $config) {
        $managerJson = & $binary service status --name $service
        if ($LASTEXITCODE -ne 0) { throw 'Cannot inspect the existing service' }
        $manager = $managerJson | ConvertFrom-Json
        if ($manager.state -ceq 'not_installed') {
            Invoke-ElzevirNative $binary @('service','install','--config',$config,'--name',$service)
            Grant-ElzevirServiceAccess $installRoot $institutionRoot $data $service
            Invoke-ElzevirNative $binary @('service','start','--name',$service)
        }
        Invoke-ElzevirNative $binary @('update','--config',$config,'--service',$service,'--version',$Version,'--package',$package,'--checksums',$sumsPath,'--confirm-update','--wait')
        return
    }
    $drive = New-Object IO.DriveInfo([IO.Path]::GetPathRoot($institutionRoot))
    if ($drive.DriveType -ne [IO.DriveType]::Fixed -or $drive.AvailableFreeSpace -lt 1073741824) { throw 'At least 1 GiB on a fixed local disk is required' }
    New-Item -ItemType Directory -Path $installRoot,$institutionRoot -Force | Out-Null
    Set-ElzevirPrivateDirectory $installRoot
    Set-ElzevirPrivateDirectory $institutionRoot
    Copy-Item -LiteralPath (Join-Path $payload 'elzevir.exe') -Destination $binary
    Invoke-ElzevirNative $binary @('init','--name',$Name,'--config',$config,'--data-dir',$data,'--login',$Login,'--listen',$Listen,'--check-port')
    Invoke-ElzevirNative $binary @('service','install','--config',$config,'--name',$service)
    $serviceAccount = 'NT SERVICE\' + $service
    & "$env:SystemRoot\System32\icacls.exe" $installRoot '/grant' "${serviceAccount}:(OI)(CI)RX" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant service executable access' }
    & "$env:SystemRoot\System32\icacls.exe" $institutionRoot '/grant' "${serviceAccount}:(OI)(CI)RX" | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant service configuration access' }
    & "$env:SystemRoot\System32\icacls.exe" $data '/grant' "${serviceAccount}:(OI)(CI)M" '/T' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot grant service data access' }
    Invoke-ElzevirNative $binary @('service','start','--name',$service)
    $healthy = $false
    for ($attempt=0; $attempt -lt 60; $attempt++) {
        & $binary status --config $config --json *> $null
        if ($LASTEXITCODE -eq 0) { $healthy = $true; break }
        Start-Sleep -Seconds 1
    }
    if (-not $healthy) { throw 'Service did not become healthy; data and configuration were preserved' }
    if ($OpenFirewall) {
        $port = [int]($Listen.Substring($Listen.LastIndexOf(':') + 1))
        New-NetFirewallRule -DisplayName "Elzevir ($Id)" -Direction Inbound -Action Allow -Protocol TCP -LocalPort $port | Out-Null
    }
    $shortcutDirectory = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs'
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut((Join-Path $shortcutDirectory "Painel do Elzevir ($Id).lnk"))
    $shortcut.TargetPath = $binary
    $shortcut.Arguments = 'panel --config "' + $config + '" --lang pt-BR'
    $shortcut.WorkingDirectory = $institutionRoot
    $shortcut.Save()
    Write-Output "Elzevir ready. Open the Start menu shortcut with Run as administrator, or: & '$binary' panel --config '$config' --lang pt-BR"
} finally {
    if (Test-Path -LiteralPath $temporary) { Remove-Item -LiteralPath $temporary -Recurse -Force }
}
} $PSBoundParameters
