# TEMPORARY. Speaks made-up heart notes with this PC's English voices into
# 16 kHz mono WAV files. No patient data and no network.
# Windows PowerShell 5.1 (System.Speech isn't in newer ones). Plain ASCII only.
param([Parameter(Mandatory = $true)][string]$Folder)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech

$notes = [ordered]@{
    '1-now' = 'The chest film was reviewed period There is now evidence of pneumonia period There are now signs of heart failure period He will be seen again in one week period'
    '2-drugs' = 'Medications colon next line semaglutide comma dronedarone comma ezetimibe comma icosapent ethyl comma and sacubitril valsartan period next line Continue empagliflozin and evolocumab period'
    '3-plain' = 'The patient is a seventy two year old man with hypertension and dyslipidemia period He denies chest pain comma shortness of breath and palpitations period On examination the blood pressure was one hundred and thirty over eighty period'
    '4-plan' = 'Impression colon next line Paroxysmal atrial fibrillation with a rapid ventricular response period next line Plan colon next line Transesophageal echocardiogram comma then cardioversion period Start apixaban five milligrams twice daily period'
}

$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(
    16000,
    [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
    [System.Speech.AudioFormat.AudioChannel]::Mono)

$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer
$voices = @($speaker.GetInstalledVoices() |
    Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'en-*' } |
    ForEach-Object { $_.VoiceInfo.Name })
Write-Output "Voices: $($voices -join ', ')"

foreach ($voice in $voices) {
    foreach ($note in $notes.Keys) {
        $name = '{0}-{1}.wav' -f ($voice -replace '[^A-Za-z]', ''), $note
        try {
            $speaker.SelectVoice($voice)
            $speaker.Rate = -1
            $speaker.SetOutputToWaveFile((Join-Path $Folder $name), $format)
            $speaker.Speak($notes[$note])
            Write-Output "Wrote $name"
        } catch {
            Write-Output "Could not write ${name}: $_"
        } finally {
            $speaker.SetOutputToNull()
        }
    }
}

# Short ones, spoken fast, so that MedASR garbles a word here and there.
$short = [ordered]@{
    'report' = 'Send the report to med A S R period'
    'letter' = 'Send the letter to the family doctor period'
    'copy' = 'Send a copy of the echocardiogram to the referring physician period'
    'drugs' = 'Semaglutide was started and dronedarone was stopped period'
    'clinic' = 'She will be seen again in the arrhythmia clinic after the ablation period'
    'echo' = 'The bicuspid aortic valve is mildly thickened with trivial regurgitation period'
}
foreach ($voice in $voices) {
    foreach ($note in $short.Keys) {
        foreach ($rate in 2, 5, 8) {
            $name = '{0}-short-{1}-{2}.wav' -f ($voice -replace '[^A-Za-z]', ''), $note, $rate
            $speaker.SelectVoice($voice)
            $speaker.Rate = $rate
            $speaker.SetOutputToWaveFile((Join-Path $Folder $name), $format)
            $speaker.Speak($short[$note])
            $speaker.SetOutputToNull()
        }
    }
}
$speaker.Dispose()
