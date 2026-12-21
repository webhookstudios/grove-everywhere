# Installs the setup program quietly, checks Grove is listed and starts, then removes it.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
$p = Start-Process -FilePath $Setup -ArgumentList $quiet -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "setup ended with $($p.ExitCode)" }
$list = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
$entry = Get-ItemProperty $list -ErrorAction SilentlyContinue | Where-Object { $_.PSObject.Properties['Publisher'] -and $_.Publisher -eq 'webhookstudios' -and $_.DisplayName -like 'Grove*' }
if (-not $entry) { throw 'Grove is not in the list of installed apps' }
if ($entry.DisplayVersion -ne $Version) { throw "listed as version $($entry.DisplayVersion), not $Version" }
$exe = Join-Path $entry.InstallLocation 'Grove.exe'
Write-Host "installed: $exe $($entry.DisplayVersion)"
$check = Start-Process -FilePath $exe -ArgumentList '--self-check' -Wait -PassThru
if ($check.ExitCode -ne 0) { throw "self-check ended with $($check.ExitCode)" }
Start-Process -FilePath (Join-Path $entry.InstallLocation 'unins000.exe') -ArgumentList $quiet -Wait
for ($i = 0; (Test-Path $exe) -and $i -lt 30; $i++) { Start-Sleep 1 }
if (Test-Path $exe) { throw 'Grove.exe is still there after removing it' }
Write-Host 'PASS: installed, checked and removed'
