# TEMPORARY, never merged: installs the new version over the last one on a
# Windows desktop, as a doctor would, and looks at what is there afterwards.
param(
    [Parameter(Mandatory = $true)][string]$Old,
    [Parameter(Mandatory = $true)][string]$New,
    [string]$Portable,
    [Parameter(Mandatory = $true)][string]$OldVersion,
    [Parameter(Mandatory = $true)][string]$NewVersion
)
$ErrorActionPreference = 'Stop'
$app = "$env:LOCALAPPDATA\Aesplin Dictation"
$data = "$env:APPDATA\com.aesplin.dictation"
$store = "$data\settings_store.json"
$logs = "$env:LOCALAPPDATA\com.aesplin.dictation\logs"
$script:passed = 0
$script:failed = 0

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Windows {
  delegate bool Each(IntPtr window, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int length);
  public static string[] Of(int process) {
    var titles = new List<string>();
    EnumWindows((window, l) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner == process && IsWindowVisible(window)) {
        var text = new StringBuilder(200); GetWindowText(window, text, 200); titles.Add(text.ToString());
      }
      return true;
    }, IntPtr.Zero);
    return titles.ToArray();
  }
}
'@

function Check([bool]$Ok, [string]$Name, [string]$Detail) {
    if ($Ok) { $script:passed++ } else { $script:failed++ }
    Write-Host "$(if ($Ok) { 'PASS' } else { 'FAIL' }) | $Name | $Detail"
}

function Save-Shot([string]$Name) {
    $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = [System.Drawing.Bitmap]::new($screen.Width, $screen.Height)
    [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
    $bytes = [System.IO.MemoryStream]::new()
    $picture.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
    $text = [Convert]::ToBase64String($bytes.ToArray())
    for ($i = 0; $i -lt $text.Length; $i += 4000) {
        Write-Host "SHOT $Name $($text.Substring($i, [Math]::Min(4000, $text.Length - $i)))"
    }
}

# Starts the app and waits for its window, then a few seconds for its page.
function Start-Aesplin([string]$Exe) {
    $process = Start-Process $Exe -PassThru -WorkingDirectory (Split-Path $Exe)
    for ($i = 0; $i -lt 120 -and -not $process.HasExited; $i++) {
        if ([Windows]::Of($process.Id) -contains 'Aesplin Dictation') { break }
        Start-Sleep -Milliseconds 250
    }
    Start-Sleep -Seconds 6
    $process
}

# A value as text, whatever the order of its keys.
function Format-Value($Value) {
    if ($Value -is [System.Collections.IDictionary]) {
        '{' + (($Value.Keys | Sort-Object | ForEach-Object { "$_=$(Format-Value $Value[$_])" }) -join ',') + '}'
    } elseif ($Value -is [array]) { '[' + (($Value | ForEach-Object { Format-Value $_ }) -join ',') + ']' }
    else { "$Value" }
}
function Read-Settings { (Get-Content -LiteralPath $store -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable).settings }
function Get-Entries {
    @(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like 'Aesplin*' })
}
function Get-Faults([string]$Folder) {
    @(Get-ChildItem $Folder -File -ErrorAction SilentlyContinue |
        Select-String -Pattern '\[ERROR\]', 'panicked' | ForEach-Object { $_.Line })
}

# --- The last version, with a doctor's settings ------------------------------
$setup = Start-Process $Old -ArgumentList '/S' -Wait -PassThru
$found = (Get-Item "$app\aesplin.exe").VersionInfo.ProductVersion
Check ($setup.ExitCode -eq 0 -and $found -eq $OldVersion) "$OldVersion installs" "exit code $($setup.ExitCode), aesplin.exe is $found"
$process = Start-Aesplin "$app\aesplin.exe"
Check (-not $process.HasExited) "$OldVersion starts" "windows: $([Windows]::Of($process.Id) -join ', ')"
Stop-Process -Id $process.Id
Start-Sleep -Seconds 2

$all = Get-Content -LiteralPath $store -Raw -Encoding utf8 | ConvertFrom-Json -AsHashtable
$all.settings.onboarding_completed = $true
$all.settings.medical_auto_punctuation = $true
$all.settings.cursor_dot = $true
$all.settings.replacements = @(@{ from = 'ivocumab'; to = 'evolocumab'; exact_case = $false; enabled = $true })
$all.settings.bindings.transcribe.current_binding = 'ctrl+alt+m'
$all | ConvertTo-Json -Depth 30 | Set-Content -LiteralPath $store -Encoding utf8NoBOM
$process = Start-Aesplin "$app\aesplin.exe"
Save-Shot 'before'
$before = Read-Settings
Check ($before.replacements[0].to -eq 'evolocumab' -and $before.bindings.transcribe.current_binding -eq 'ctrl+alt+m') `
    "$OldVersion has the doctor's settings" "$($before.Count) settings"

# --- The new version over it, while the old one runs -------------------------
$setup = Start-Process $New -ArgumentList '/S' -Wait -PassThru
$process.Refresh()
$found = (Get-Item "$app\aesplin.exe").VersionInfo.ProductVersion
Check ($setup.ExitCode -eq 0 -and $found -eq $NewVersion) "$NewVersion installs over it" "exit code $($setup.ExitCode), aesplin.exe is $found; the running $OldVersion was closed: $($process.HasExited)"
$entries = Get-Entries
Check ($entries.Count -eq 1 -and $entries[0].DisplayVersion -eq $NewVersion) 'Windows lists it once' "$(($entries | ForEach-Object { "$($_.DisplayName) $($_.DisplayVersion)" }) -join ', ')"
$signature = Get-AuthenticodeSignature "$app\aesplin.exe"
Write-Host "INFO | signature | $($signature.Status)"

$began = Get-Date
$process = Start-Aesplin "$app\aesplin.exe"
Save-Shot 'after'
Check (-not $process.HasExited -and [Windows]::Of($process.Id) -contains 'Aesplin Dictation') "$NewVersion starts" "windows: $([Windows]::Of($process.Id) -join ', ')"
$after = Read-Settings
$changed = @($before.Keys | Where-Object {
        (Format-Value $before[$_]) -ne (Format-Value $after[$_]) })
Check ($changed.Count -eq 0) 'the settings are kept' "$($before.Count) before, $($after.Count) after; changed: $($changed -join ', ')"
Write-Host "INFO | new settings | $(@($after.Keys | Where-Object { -not $before.ContainsKey($_) }) -join ', ')"
$faults = Get-Faults $logs
Check ($faults.Count -eq 0) 'no errors in its log' "$($faults.Count): $($faults | Select-Object -First 3)"
Get-ChildItem $logs -File | ForEach-Object { Get-Content $_.FullName -Tail 25 } | ForEach-Object { Write-Host "LOG $_" }
Stop-Process -Id $process.Id
Start-Sleep -Seconds 2

# --- The portable copy ---------------------------------------------------------
if ($Portable) {
    $folder = (Resolve-Path $Portable).Path
    $found = (Get-Item "$folder\aesplin.exe").VersionInfo.ProductVersion
    $stamp = (Get-Item $store).LastWriteTimeUtc
    $process = Start-Aesplin "$folder\aesplin.exe"
    Save-Shot 'portable'
    Check (-not $process.HasExited -and $found -eq $NewVersion) 'the portable copy starts' "aesplin.exe is $found; windows: $([Windows]::Of($process.Id) -join ', ')"
    Check ((Test-Path "$folder\Data\settings_store.json") -and (Get-Item $store).LastWriteTimeUtc -eq $stamp) `
        'it keeps its settings beside itself' "$((Get-ChildItem "$folder\Data" -ErrorAction SilentlyContinue).Name -join ', ')"
    $faults = Get-Faults "$folder\Data\logs"
    Check ($faults.Count -eq 0) 'no errors in the portable copy''s log' "$($faults.Count): $($faults | Select-Object -First 3)"
    Stop-Process -Id $process.Id
}

Write-Host "===== $script:passed passed, $script:failed failed ====="
if ($script:failed -gt 0 -or $script:passed -eq 0) { exit 1 }
