# TEMPORARY. Speaks the ends of made-up sentences with this PC's English voices
# into 16 kHz mono WAV files, and lists them in list.txt, one a line:
# voice|medical or everyday|file|before the cursor|how it goes on.
# No patient data and no network.
# Windows PowerShell 5.1 (System.Speech isn't in newer ones). Plain ASCII only.
param([Parameter(Mandatory = $true)][string]$Folder)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech

# Mode, what stands before the cursor, what is said, and how that has to go on.
$notes = @(
    @('medical', 'The patient has', 'mild shortness of breath period', 'mild shortness'),
    @('medical', 'Lungs are', 'clear to auscultation period', 'clear to'),
    @('medical', 'He was started on', 'metoprolol twenty five milligrams twice daily period', 'metoprolol 25'),
    @('medical', 'Exam shows', 'severe aortic stenosis period', 'severe aortic'),
    @('medical', 'She', 'denies chest pain period', 'denies chest'),
    @('medical', 'The carotid', 'Doppler was normal period', 'Doppler was'),
    @('medical', 'We arranged a', 'Holter monitor for two days period', 'Holter monitor'),
    @('medical', 'He takes', 'Lasix forty milligrams daily period', 'Lasix 40'),
    @('medical', 'The lungs are clear.', 'blood pressure is normal period', 'Blood pressure'),
    @('medical', 'The', 'MRI of the heart was normal period', 'MRI of'),
    @('everyday', 'Thank you for', 'sending the report to me yesterday', 'sending the'),
    @('everyday', 'The meeting is', 'moved to Thursday afternoon', 'moved to'),
    @('everyday', 'I will be there on', 'Thursday afternoon with the new schedule', 'Thursday afternoon'),
    @('everyday', 'We talked to', 'Jennifer about the new schedule', 'Jennifer about'),
    @('everyday', 'Thank you.', 'looking forward to seeing you next week', 'Looking forward'),
    @('date', 'Compared to', 'May twenty twenty six comma pericardial effusion appears larger period', 'May 2026'),
    @('date', 'He was last seen on', 'May twenty twenty six period', 'May 2026'),
    @('date', '', 'Echocardiogram from March twenty twenty five showed an ejection fraction of forty five percent period', 'Echocardiogram from March 2025'),
    @('date', '', 'He was seen on February twenty first comma twenty twenty six period', 'He was seen on February 21'),
    @('date', '', 'He had a stent placed in August twenty twenty four period', 'He had a stent placed in August 2024'),
    @('date', '', 'Compared to November twenty twenty three comma the left ventricle is smaller period', 'Compared to November 2023'),
    @('date', '', 'The pacemaker was checked in January twenty twenty six and is working well period', 'The pacemaker was checked in January 2026'),
    @('date', '', 'Since October twenty twenty five he has been free of angina period', 'Since October 2025'))

$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(
    16000,
    [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
    [System.Speech.AudioFormat.AudioChannel]::Mono)

$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
$voices = @($speaker.GetInstalledVoices() |
    Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'en-*' } |
    ForEach-Object { $_.VoiceInfo.Name })
Write-Output "Voices: $($voices -join ', ')"
$list = New-Object System.Collections.Generic.List[string]

function Speak([string]$File, [int]$Rate, [string]$Text) {
    $speaker.Rate = $Rate
    $speaker.SetOutputToWaveFile((Join-Path $Folder $File), $format)
    $speaker.Speak($Text)
    $speaker.SetOutputToNull()
}

foreach ($voice in $voices) {
    $speaker.SelectVoice($voice)
    $short = $voice -replace '^Microsoft | Desktop$|[^A-Za-z]', ''
    for ($n = 0; $n -lt $notes.Count; $n++) {
        $file = '{0}-note-{1}.wav' -f $short, $n
        Speak $file 0 $notes[$n][2]
        $list.Add(('{0}|{1}|{2}|{3}|{4}' -f $short, $notes[$n][0], $file, $notes[$n][1], $notes[$n][3]))
    }
}
$speaker.Dispose()
[System.IO.File]::WriteAllLines((Join-Path $Folder 'list.txt'), $list)
Write-Output "Wrote $($list.Count) recordings"
