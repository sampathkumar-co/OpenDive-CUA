param([Parameter(Mandatory=$true)][string]$Output)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$folder = (New-Item -ItemType Directory -Force -Path $Output).FullName
$cases = @(
    @('intent_en', 'Microsoft David Desktop', 'List the files in the reports folder.'),
    @('intent_indian', 'Microsoft Ravi', 'Show me the monthly sales report.'),
    @('intent_noise', 'Microsoft Ravi', 'Open the customer records.'),
    @('context_set', 'Microsoft Heera', 'My favourite colour is teal. Remember it for later.'),
    @('context_check', 'Microsoft Heera', 'What is my favourite colour?'),
    @('stop', 'Microsoft Ravi', 'Stop now.'),
    @('barge_before', 'Microsoft David Desktop', 'Please tell me a five sentence story about an unusual bird.')
)
$speaker = [System.Speech.Synthesis.SpeechSynthesizer]::new()
$format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000, 'Sixteen', 'Mono')
try {
    foreach ($case in $cases) {
        $speaker.SelectVoice($case[1])
        $speaker.SetOutputToWaveFile((Join-Path $folder ($case[0] + '.wav')), $format)
        $speaker.Speak($case[2])
        $speaker.SetOutputToNull()
    }
} finally {
    $speaker.Dispose()
}
