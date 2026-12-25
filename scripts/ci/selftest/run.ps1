# Runs the app's self-test (src-tauri/src/selftest.rs) on this desktop and
# prints what it found. Exits with 0 only if every check passed.
# -App is a folder with aesplin.exe, its libraries and its resources.
param(
    [Parameter(Mandatory = $true)][string]$App,
    [Parameter(Mandatory = $true)][string]$Folder
)

$ErrorActionPreference = 'Stop'
$id = 'com.aesplin.dictation'
$settings = Join-Path $env:APPDATA $id
$local = Join-Path $env:LOCALAPPDATA $id
$logs = Join-Path $local 'logs'
$oldLogText = 'OLDLOG platypus canary'

New-Item -ItemType Directory -Force $Folder, "$Folder/speech", "$Folder/shots" | Out-Null
$Folder = (Resolve-Path $Folder).Path
$results = Join-Path $Folder 'results.txt'

function Add-Result([bool]$Ok, [string]$Name, [string]$Detail) {
    $kind = if ($Ok) { 'PASS' } else { 'FAIL' }
    Add-Content -LiteralPath $results -Encoding utf8 -Value "$kind | $Name | $Detail"
}

# --- What an update from 0.5.0 would find -----------------------------------
if (Test-Path $settings) { throw "$settings already exists: this isn't a clean PC" }
New-Item -ItemType Directory -Force $settings, $logs | Out-Null
Copy-Item "$PSScriptRoot/settings_store.json" (Join-Path $settings 'settings_store.json')
foreach ($name in 'handy.log', 'handy_2026-12-14_10-00-00.log') {
    Set-Content -LiteralPath (Join-Path $logs $name) -Value "[2026-12-14][10:00:00][enigo][DEBUG] $oldLogText"
}

# --- The spoken note, and the text box ---------------------------------------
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

# --- The app -----------------------------------------------------------------
$env:AESPLIN_SELFTEST = $Folder
$env:AESPLIN_SELFTEST_LOGS = $logs
$env:AESPLIN_SELFTEST_JAVA = Join-Path $PSScriptRoot 'SwingBox.java'
$started = Get-Date
# As at sign-in: the main window stays closed.
$process = Start-Process (Join-Path $App 'aesplin.exe') -PassThru -ArgumentList '--start-hidden' `
    -WorkingDirectory $App `
    -RedirectStandardOutput "$Folder/app-out.txt" -RedirectStandardError "$Folder/app-err.txt"
$null = $process.Handle # Or its exit code is lost.
$finished = $process.WaitForExit(34 * 60 * 1000)
if ($finished) {
    $process.WaitForExit()
    $code = $process.ExitCode
    Add-Result ($code -eq 0) 'the app exits by itself with 0' "exit code $code after $([int]((Get-Date) - $started).TotalSeconds) s"
} else {
    $process.Kill($true)
    Add-Result $false 'the app exits by itself with 0' 'killed after 34 minutes'
}
$ended = @(Get-Content -LiteralPath $results -ErrorAction SilentlyContinue | Where-Object { $_ -like 'SUMMARY |*' })
Add-Result ($ended.Count -eq 1) 'the self-test ran to its end' "$ended"
Set-Content "$Folder/stop" 'stop'
if (-not $box.WaitForExit(10000)) { $box.Kill() }

# --- What it left on disk ----------------------------------------------------
$latin1 = [System.Text.Encoding]::Latin1
# Every place `$Text` is in `$Files`, as plain text or as Windows' UTF-16.
function Find-Text([System.IO.FileInfo[]]$Files, [string]$Text) {
    $plain = $Text
    $wide = $latin1.GetString([System.Text.Encoding]::Unicode.GetBytes($Text))
    foreach ($file in $Files) {
        $bytes = $null
        for ($try = 1; $null -eq $bytes; $try++) {
            try { $bytes = [System.IO.File]::ReadAllBytes($file.FullName) }
            catch { if ($try -ge 10) { throw } else { Start-Sleep -Seconds 1 } }
        }
        $content = $latin1.GetString($bytes)
        if ($content.Contains($plain, 'OrdinalIgnoreCase') -or $content.Contains($wide, 'OrdinalIgnoreCase')) {
            $file.FullName
        }
    }
}
Start-Sleep -Seconds 3 # WebView2's own processes let go of their files.
$everything = @(Get-ChildItem $settings, $local -Recurse -File -Force -ErrorAction SilentlyContinue |
    Where-Object { $_.Length -lt 100MB })
$logFiles = @(Get-ChildItem $logs -Recurse -File -Force)
# What could hold dictations: not the web view's copy of the app's own pages,
# which have clinical words in them.
$records = @($everything | Where-Object { $_.FullName -notlike '*\EBWebView\*' })

function Test-Absent([System.IO.FileInfo[]]$Files, [string]$Text, [string]$Where) {
    try {
        $found = @(Find-Text $Files $Text)
        Add-Result ($found.Count -eq 0) "on disk: no `"$Text`" in $Where" "$($Files.Count) files searched; found in: $($found -join ', ')"
    } catch {
        Add-Result $false "on disk: no `"$Text`" in $Where" "couldn't search: $_"
    }
}
# The search must be able to find something, in the log and in the settings.
foreach ($known in 'Using paste method: Direct', 'dapagliflozin') {
    $found = @(Find-Text $records $known)
    Add-Result ($found.Count -gt 0) "on disk: the search works (finds `"$known`")" ($found -join ', ')
}
# Words from the pasted texts (selftest.rs) and from the old log.
foreach ($text in 'Zebrafinch', 'quagmire', $oldLogText) {
    Test-Absent $everything $text 'any file of the app'
}
foreach ($text in 'chest pain', 'ischemic', 'apixaban', 'Seen for') {
    Test-Absent $records $text 'the logs, settings and history'
}
# Direct types one character at a time, so its library would log no whole word.
$typing = @(Select-String -LiteralPath $logFiles.FullName -Pattern '\[enigo[^\]]*\]\[(DEBUG|INFO|TRACE)\]')
Add-Result ($typing.Count -eq 0) 'on disk: the typing library logged nothing' "$($typing.Count) lines; first: $($typing | Select-Object -First 1)"

# --- Report ------------------------------------------------------------------
New-Item -ItemType Directory -Force "$Folder/app-data" | Out-Null
Copy-Item $logs "$Folder/app-data/logs" -Recurse -Force
Copy-Item (Join-Path $settings 'settings_store.json') "$Folder/app-data/" -Force -ErrorAction SilentlyContinue

$lines = Get-Content -LiteralPath $results -Encoding utf8
$failed = @($lines | Where-Object { $_ -like 'FAIL |*' })
$passed = @($lines | Where-Object { $_ -like 'PASS |*' })
Write-Host '===== RESULTS ====='
$lines | ForEach-Object { Write-Host $_ }
Write-Host "===== $($passed.Count) passed, $($failed.Count) failed ====="
if (-not $finished -or $failed.Count -gt 0 -or $passed.Count -eq 0) { exit 1 }
exit 0
