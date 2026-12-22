# SPDX-License-Identifier: GPL-3.0-or-later
# Restores a fictional library on Windows as an account without administrator rights
# (docs/specs/operations/backup.md, "Security ACLs on Windows"). Run it elevated: it makes
# a temporary local account, runs the checks as that account, and removes it.
param(
    [string] $Elzevir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target\debug\elzevir.exe'),
    [ValidateSet('all', 'personal', 'service', 'closed')] [string] $Phase = 'all',
    [string] $Root = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
function Assert-True([bool] $Value, [string] $Message) { if (-not $Value) { throw $Message } }
function Test-Administrator {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    return ([Security.Principal.WindowsPrincipal] $identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
function Invoke-Elzevir([string[]] $Arguments, [string] $Line = '') {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Elzevir
    $start.Arguments = ($Arguments | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $start.WorkingDirectory = $Root
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($start)
    $errors = $process.StandardError.ReadToEndAsync()
    if ($Line) { $process.StandardInput.WriteLine($Line) }
    $process.StandardInput.Close()
    $output = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    return [pscustomobject]@{ Code = $process.ExitCode; Output = $output; Errors = $errors.Result }
}
function Invoke-Done([string[]] $Arguments, [string] $Line = '') {
    $result = Invoke-Elzevir $Arguments $Line
    Assert-True ($result.Code -eq 0) "elzevir $($Arguments -join ' ') failed: $($result.Errors)"
    return $result.Output
}
function Assert-Refused([string[]] $Arguments) {
    $before = Get-Listing
    $result = Invoke-Elzevir $Arguments
    Assert-True ($result.Code -ne 0) "elzevir $($Arguments -join ' ') was not refused"
    Assert-True ($result.Errors.Contains('Run as administrator')) "The refusal does not say what to do: $($result.Errors)"
    $changed = @(Compare-Object -CaseSensitive $before (Get-Listing) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
    Assert-True ($changed.Count -eq 0) "A refused command changed files: $($changed -join '; ')"
}
# Every readable path with its size and time, so a refusal can be shown to change nothing.
# The account's own temporary folder and the logs of this script are not the institution's.
function Get-Listing {
    $scratch = Join-Path $Root 'temp'
    return @(Get-ChildItem -LiteralPath $Root -Recurse -Force -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -notlike 'phase-*' -and -not $_.FullName.StartsWith($scratch) } | Sort-Object FullName |
        ForEach-Object { $size = if ($_.PSIsContainer) { 0 } else { $_.Length }; "$($_.FullName) $size $($_.LastWriteTimeUtc.Ticks)" })
}
function Get-Kept { return @(Get-ChildItem -LiteralPath $Root -Force -Directory | Where-Object { $_.Name -like '.elzevir-*' }) }
function Get-Copies { return @((Invoke-Done @('backup', 'previous-copies', '--data-dir', $library) | ConvertFrom-Json).previous_copies) }

if ($Phase -ne 'all') {
    # As the ordinary account.
    Assert-True (-not (Test-Administrator)) 'This phase must not have administrator rights'
    $env:TEMP = Join-Path $Root 'temp'
    $env:TMP = $env:TEMP
}
$library = if ($Root) { Join-Path $Root 'library' } else { '' }
$image = if ($Root) { Join-Path $Root 'copy.elzevir.zst' } else { '' }
$restore = @('backup', 'restore', '--input', $image, '--data-dir', $library, '--confirm-restore')

if ($Phase -eq 'personal') {
    Invoke-Done @('init', '--name', 'Fictional library', '--data-dir', $library, '--profile', 'public', '--lang', 'en', '--password-stdin') 'Fictional-Pass-2026!' | Out-Null
    Invoke-Done @('backup', 'snapshot-zst', '--data-dir', $library, '--output', $image, '--full') | Out-Null
    Invoke-Done $restore | Out-Null
    $copies = @(Get-Copies)
    Assert-True ($copies.Count -eq 1) 'The restore did not keep one previous copy'
    Assert-True (@(Get-Kept).Count -eq 1) 'The restore left a staging folder behind'
    $sid = [Security.Principal.SecurityIdentifier]
    $kept = @(Get-Kept)[0]
    $acl = Get-Acl -LiteralPath $kept.FullName
    $accounts = @($acl.GetAccessRules($true, $true, $sid) | ForEach-Object { $_.IdentityReference.Value } | Sort-Object -Unique)
    Assert-True ($acl.AreAccessRulesProtected) 'The previous copy inherits permissions'
    Assert-True (($accounts -join ' ') -ceq 'S-1-3-4 S-1-5-18 S-1-5-32-544') "Unexpected access to the previous copy: $accounts"
    Assert-True ($acl.GetOwner($sid).Value -ceq [Security.Principal.WindowsIdentity]::GetCurrent().User.Value) 'The previous copy belongs to another account'
    $id = $copies[0].id
    Invoke-Done @('backup', 'restore-previous-copy', '--data-dir', $library, '--id', $id, '--dry-run') | Out-Null
    $back = Invoke-Done @('backup', 'restore-previous-copy', '--data-dir', $library, '--id', $id, '--confirm-restore') | ConvertFrom-Json
    Assert-True ($back.state -ceq 'put_back') 'The previous copy was not put back'
    Invoke-Done @('backup', 'remove-previous-copy', '--data-dir', $library, '--id', $id, '--confirm-removal') | Out-Null
    Invoke-Done @('backup', 'remove-leftovers', '--data-dir', $library, '--dry-run') | Out-Null
    Assert-True (@(Get-Kept).Count -eq 0) 'The previous copy was not removed'
    Write-Output 'personal: restored, put back and removed without administrator rights'
} elseif ($Phase -eq 'service') {
    Assert-Refused $restore
    Assert-True (@(Get-Kept).Count -eq 0) 'A refused restore left a folder behind'
    Write-Output 'service: refused before any change'
} elseif ($Phase -eq 'closed') {
    $kept = @(Get-Kept)[0]
    $folder = $kept.Name
    $id = $folder.Substring($folder.Length - 32)
    Assert-Refused @('backup', 'restore-previous-copy', '--data-dir', $library, '--id', $id, '--confirm-restore')
    Assert-Refused @('backup', 'remove-previous-copy', '--data-dir', $library, '--id', $id, '--confirm-removal')
    Assert-Refused @('backup', 'remove-leftovers', '--data-dir', $library, '--confirm-removal')
    # A restore of its own still works beside the closed copy.
    Invoke-Done $restore | Out-Null
    Assert-True (@(Get-Kept).Count -eq 2) 'The ordinary restore did not keep its own copy'
    Write-Output 'closed: the elevated copy asks for an administrator, a new restore does not'
} else {
    Assert-True (Test-Administrator) 'Run this check from an elevated PowerShell'
    $Root = Join-Path $env:SystemDrive ('elzevir-restore-' + [Guid]::NewGuid().ToString('N').Substring(0, 12))
    $library = Join-Path $Root 'library'
    $restore = @('backup', 'restore', '--input', (Join-Path $Root 'copy.elzevir.zst'), '--data-dir', $library, '--confirm-restore')
    $name = 'elz' + [Guid]::NewGuid().ToString('N').Substring(0, 12)
    $password = ConvertTo-SecureString ('Aa1!' + [Guid]::NewGuid().ToString('N')) -AsPlainText -Force
    New-Item -ItemType Directory -Path $Root | Out-Null
    $account = New-LocalUser -Name $name -Password $password -Description 'Elzevir restore check'
    try {
        # As in a profile folder: SYSTEM, Administrators and the account itself.
        & icacls.exe $Root /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' "*$($account.SID.Value):(OI)(CI)F" /Q | Out-Null
        Assert-True ($LASTEXITCODE -eq 0) 'Cannot prepare the test folder'
        New-Item -ItemType Directory -Path (Join-Path $Root 'temp') | Out-Null
        Copy-Item -LiteralPath $Elzevir -Destination (Join-Path $Root 'elzevir.exe')
        Copy-Item -LiteralPath $PSCommandPath -Destination (Join-Path $Root 'check.ps1')
        $Elzevir = Join-Path $Root 'elzevir.exe'
        $credential = New-Object Management.Automation.PSCredential("$env:COMPUTERNAME\$name", $password)
        function Invoke-Phase([string] $Name) {
            $output = Join-Path $Root "phase-$Name.log"
            $failure = Join-Path $Root "phase-$Name-errors.log"
            $process = Start-Process -FilePath "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" `
                -ArgumentList '-NoLogo', '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', "$Root\check.ps1", '-Elzevir', $Elzevir, '-Phase', $Name, '-Root', $Root `
                -Credential $credential -WorkingDirectory $Root -RedirectStandardOutput $output -RedirectStandardError $failure -Wait -PassThru
            Get-Content -LiteralPath $output | Write-Host
            if ($process.ExitCode -ne 0) { throw "Phase $Name failed: $(Get-Content -LiteralPath $failure -Raw)" }
        }
        Invoke-Phase 'personal'
        Invoke-Done $restore | Out-Null
        Assert-True (@(Get-Kept).Count -eq 1) 'The elevated restore did not keep one previous copy'
        Invoke-Phase 'closed'
        foreach ($copy in @(Get-Copies)) {
            Invoke-Done @('backup', 'remove-previous-copy', '--data-dir', $library, '--id', $copy.id, '--confirm-removal') | Out-Null
        }
        # SERVICE stands in for the virtual account of an institution run by a service.
        & icacls.exe $library /grant '*S-1-5-6:(OI)(CI)M' /Q | Out-Null
        Assert-True ($LASTEXITCODE -eq 0) 'Cannot grant the service account'
        Invoke-Phase 'service'
    } finally {
        Remove-LocalUser -Name $name
        Remove-Item -LiteralPath $Root -Recurse -Force -ErrorAction SilentlyContinue
    }
    Write-Output 'Personal restore without administrator rights: all phases passed'
}
