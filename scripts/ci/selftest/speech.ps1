# TEMPORARY. Speaks the lessons and made-up notes with this PC's English voices
# into 16 kHz mono WAV files, and lists them in list.txt, one a line:
# lesson|voice|word|file, or note|voice|medical or everyday|file|text.
# No patient data and no network.
# Windows PowerShell 5.1 (System.Speech isn't in newer ones). Plain ASCII only.
param([Parameter(Mandatory = $true)][string]$Folder)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech

$words = 'Mansouri', 'Obicetrapib', 'Dr. Borg', 'Farapulse'
# What the page asks for, one after the other, and how fast it is said.
$lesson = @(
    @(-2, '{0}'),
    @(0, '{0}'),
    @(-1, 'We talked about {0} again this morning.'),
    @(0, 'Please send the {0} report to me today.'),
    # Only if it sounded different each time.
    @(1, 'We talked about {0} again this morning.'),
    @(-2, 'Please send the {0} report to me today.'))
$notes = @(
    @('medical', -1, 'Mr. Mansouri was seen in the clinic today period He denies chest pain comma shortness of breath and palpitations period I will see Mr. Mansouri again in six months period'),
    @('medical', 0, 'He was started on Obicetrapib ten milligrams once daily period There are no side effects from Obicetrapib period His blood pressure was one hundred and thirty over eighty period'),
    @('medical', -1, 'She was referred by Dr. Borg for atrial fibrillation period We discussed Farapulse ablation comma and she would like to go ahead period next line Copy to Dr. Borg period'),
    @('medical', 1, 'Impression colon next line There is no Farapulse complication period Mansouri was not dizzy period Plan colon next line Hold Obicetrapib for one week period'),
    @('everyday', -1, 'Dear Dr. Borg, thank you for seeing Mr. Mansouri last week. He is doing well after the Farapulse procedure.'),
    @('everyday', 0, 'Please call Mansouri about the Obicetrapib study, and send a copy of the letter to Dr. Borg.'),
    # Nothing in these was taught.
    @('medical', 0, 'The patient is a seventy two year old man with hypertension and dyslipidemia period He denies chest pain comma shortness of breath and palpitations period On examination the blood pressure was normal period Continue empagliflozin and evolocumab period'),
    @('everyday', 0, 'Thank you for your letter. I agree that the meeting should be moved to Thursday afternoon, and I will bring the new schedule with me.'))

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
    for ($w = 0; $w -lt $words.Count; $w++) {
        for ($n = 0; $n -lt $lesson.Count; $n++) {
            $file = '{0}-lesson-{1}-{2}.wav' -f $short, $w, $n
            Speak $file $lesson[$n][0] ($lesson[$n][1] -f $words[$w])
            $list.Add(('lesson|{0}|{1}|{2}' -f $short, $words[$w], $file))
        }
    }
    for ($n = 0; $n -lt $notes.Count; $n++) {
        $file = '{0}-note-{1}.wav' -f $short, $n
        Speak $file $notes[$n][1] $notes[$n][2]
        $list.Add(('note|{0}|{1}|{2}|{3}' -f $short, $notes[$n][0], $file, $notes[$n][2]))
    }
}
$speaker.Dispose()
[System.IO.File]::WriteAllLines((Join-Path $Folder 'list.txt'), $list)
Write-Output "Wrote $($list.Count) recordings"
