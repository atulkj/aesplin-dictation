# TEMPORARY. Runs the app's self-test (src-tauri/src/selftest.rs) on this
# desktop and prints what it found. Exits with 0 only if every check passed.
# -App is a folder with aesplin.exe, its libraries and its resources.
param(
    [Parameter(Mandatory = $true)][string]$App,
    [Parameter(Mandatory = $true)][string]$Folder
)

$ErrorActionPreference = 'Stop'
$id = 'com.aesplin.dictation'
$settings = Join-Path $env:APPDATA $id
$logs = Join-Path (Join-Path $env:LOCALAPPDATA $id) 'logs'

New-Item -ItemType Directory -Force $Folder, "$Folder/speech", "$Folder/shots" | Out-Null
$Folder = (Resolve-Path $Folder).Path
$results = Join-Path $Folder 'results.txt'

if (Test-Path $settings) { throw "$settings already exists: this isn't a clean PC" }
New-Item -ItemType Directory -Force $settings, $logs | Out-Null
Copy-Item "$PSScriptRoot/settings_store.json" (Join-Path $settings 'settings_store.json')

$windowsPowerShell = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
& $windowsPowerShell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot/speech.ps1" $Folder/speech

# -NoNewWindow: a console window of its own could come to the front.
$box = Start-Process $windowsPowerShell -PassThru -NoNewWindow `
    -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSScriptRoot\box.ps1`"", "`"$Folder`"" `
    -RedirectStandardOutput "$Folder/box-out.txt" -RedirectStandardError "$Folder/box-err.txt"
for ($i = 0; $i -lt 60 -and -not (Test-Path "$Folder/box.json"); $i++) { Start-Sleep -Milliseconds 500 }
if (-not (Test-Path "$Folder/box.json")) {
    Get-Content "$Folder/box-out.txt", "$Folder/box-err.txt" -ErrorAction SilentlyContinue
    throw 'The text box never opened'
}

$env:AESPLIN_SELFTEST = $Folder
$started = Get-Date
# As at sign-in: the main window stays closed.
$process = Start-Process (Join-Path $App 'aesplin.exe') -PassThru -ArgumentList '--start-hidden' `
    -WorkingDirectory $App `
    -RedirectStandardOutput "$Folder/app-out.txt" -RedirectStandardError "$Folder/app-err.txt"
$null = $process.Handle # Or its exit code is lost.

# What the app and its two workers hold in memory, every 3 seconds.
$last = ''
while (-not $process.WaitForExit(3000) -and ((Get-Date) - $started).TotalMinutes -lt 30) {
    $all = @(Get-Process aesplin -ErrorAction SilentlyContinue)
    $line = ($all | Sort-Object WorkingSet64 | ForEach-Object {
        '{0:n0}/{1:n0}' -f ($_.WorkingSet64 / 1MB), ($_.PrivateMemorySize64 / 1MB) }) -join ' '
    if ($line -ne $last) {
        Add-Content "$Folder/memory.txt" ('{0,5:n0} s: {1}' -f ((Get-Date) - $started).TotalSeconds, $line)
        $last = $line
    }
}
if ($process.HasExited) {
    Add-Content -LiteralPath $results -Encoding utf8 -Value "INFO | the app exits by itself | exit code $($process.ExitCode)"
} else {
    $process.Kill($true)
    Add-Content -LiteralPath $results -Encoding utf8 -Value 'FAIL | the app exits by itself | killed after 30 minutes'
}
Set-Content "$Folder/stop" 'stop'
if (-not $box.WaitForExit(10000)) { $box.Kill() }

$lines = Get-Content -LiteralPath $results -Encoding utf8
$failed = @($lines | Where-Object { $_ -like 'FAIL |*' })
$passed = @($lines | Where-Object { $_ -like 'PASS |*' })
Write-Host '===== RESULTS ====='
$lines | ForEach-Object { Write-Host $_ }
Write-Host '===== MEMORY (working set/private, in MB, of each process) ====='
Get-Content "$Folder/memory.txt" -ErrorAction SilentlyContinue | ForEach-Object { Write-Host $_ }
Write-Host "===== $($passed.Count) passed, $($failed.Count) failed ====="
if ($failed.Count -gt 0 -or $passed.Count -eq 0) { exit 1 }
exit 0
