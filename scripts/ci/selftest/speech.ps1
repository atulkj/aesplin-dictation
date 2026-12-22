# Speaks a made-up cardiology note with every English voice this PC has, at two
# speeds, into 16 kHz mono WAV files. No patient data and no network.
# Windows PowerShell 5.1 (System.Speech isn't in newer ones). Plain ASCII only.
param([Parameter(Mandatory = $true)][string]$Folder)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech

$note = 'Impression colon no acute ischemic changes period next line ' +
    'the patient was started on apixaban five milligrams twice daily period'

$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(
    16000,
    [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
    [System.Speech.AudioFormat.AudioChannel]::Mono)

$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
$voices = @($speaker.GetInstalledVoices() |
    Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'en-*' } |
    ForEach-Object { $_.VoiceInfo.Name })
Write-Output "Voices: $($voices -join ', ')"

$number = 0
foreach ($rate in 0, -3) {
    foreach ($voice in $voices) {
        $number++
        $name = '{0:d2}-{1}-rate{2}.wav' -f $number, ($voice -replace '[^A-Za-z]', ''), $rate
        try {
            $speaker.SelectVoice($voice)
            $speaker.Rate = $rate
            $speaker.SetOutputToWaveFile((Join-Path $Folder $name), $format)
            $speaker.Speak($note)
            Write-Output "Wrote $name"
        } catch {
            Write-Output "Could not write ${name}: $_"
        } finally {
            $speaker.SetOutputToNull()
        }
    }
}
$speaker.Dispose()
