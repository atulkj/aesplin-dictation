# The app that the self-test pastes into: a plain window with a text box, in a
# process of its own. 25 times a second it writes what the box holds, and
# whether its window is in front, to box.json. It also takes the screenshots.
# Windows PowerShell 5.1. Plain ASCII only: 5.1 misreads anything else.
param([Parameter(Mandatory = $true)][string]$Folder)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace SelfTest -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
'@

$script:n = 0
$script:deactivated = 0
$script:utf8 = New-Object System.Text.UTF8Encoding($false)
$script:stateFile = Join-Path $Folder 'box.json'
$script:shotRequest = Join-Path $Folder 'shot.req'
$script:stopFile = Join-Path $Folder 'stop'

$form = New-Object System.Windows.Forms.Form
$form.Text = 'Self-test text box'
$form.StartPosition = 'Manual'
$form.Location = New-Object System.Drawing.Point(60, 60)
$form.Size = New-Object System.Drawing.Size(520, 340)

$box = New-Object System.Windows.Forms.TextBox
$box.Multiline = $true
$box.AcceptsReturn = $true
$box.AcceptsTab = $true
$box.WordWrap = $true
$box.Dock = 'Fill'
$box.Font = New-Object System.Drawing.Font('Segoe UI', 14)
$form.Controls.Add($box)
$form.ActiveControl = $box

# What to do with Ctrl+V: late.txt holds how many milliseconds to be late,
# "swallow" to ignore it, or "ansi" to ask for plain text as old programs do.
$script:lateFile = Join-Path $Folder 'late.txt'
$box.Add_KeyDown({
    if (-not $_.Control -or $_.KeyCode -ne [System.Windows.Forms.Keys]::V) { return }
    if (-not (Test-Path -LiteralPath $script:lateFile)) { return }
    $plan = [System.IO.File]::ReadAllText($script:lateFile).Trim()
    if ($plan -eq 'swallow') {
        $_.SuppressKeyPress = $true
    } elseif ($plan -eq 'ansi') {
        $_.SuppressKeyPress = $true
        $box.SelectedText = [System.Windows.Forms.Clipboard]::GetText([System.Windows.Forms.TextDataFormat]::Text)
    } elseif ([int]$plan -gt 0) {
        Start-Sleep -Milliseconds ([int]$plan)
    }
})

$form.Add_Deactivate({ $script:deactivated++ })

function Write-State {
    $script:n++
    $front = [SelfTest.Native]::GetForegroundWindow()
    $state = @{
        n = $script:n
        form = $form.Handle.ToInt64()
        box = $box.Handle.ToInt64()
        text = $box.Text
        foreground = ($front -eq $form.Handle)
        deactivated = $script:deactivated
    }
    $json = ConvertTo-Json -InputObject $state -Compress
    # In place: the app reads again when it finds half a file.
    [System.IO.File]::WriteAllText($script:stateFile, $json, $script:utf8)
}

function Save-Screenshot([string]$Path) {
    $area = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $bitmap = New-Object System.Drawing.Bitmap($area.Width, $area.Height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
        $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $bitmap.Dispose()
    }
}

$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 40
$timer.Add_Tick({
    try { Write-State } catch { Write-Output "state: $_" }
    if (Test-Path -LiteralPath $script:shotRequest) {
        try {
            Save-Screenshot ([System.IO.File]::ReadAllText($script:shotRequest).Trim())
        } catch { Write-Output "screenshot: $_" }
        try { Remove-Item -LiteralPath $script:shotRequest -Force } catch { Write-Output "$_" }
    }
    if (Test-Path -LiteralPath $script:stopFile) { $form.Close() }
})
$form.Add_Shown({
    $form.Activate()
    [void]$box.Focus()
    $timer.Start()
})

[System.Windows.Forms.Application]::Run($form)
Write-Output "closed after $script:n states"
