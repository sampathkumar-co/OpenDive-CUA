param([string]$OutDir)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$root=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
New-Item -ItemType Directory -Force $root | Out-Null
$s=New-Object System.Speech.Synthesis.SpeechSynthesizer
$voices=@($s.GetInstalledVoices() | Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.Name -eq 'en-US'} | ForEach-Object {$_.VoiceInfo.Name})
if($voices.Count -lt 2){throw 'Expected two English voices'}
$fmt=New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000,[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,[System.Speech.AudioFormat.AudioChannel]::Mono)
$phrases=@('list files','check notes','read notes','show files','stop now','cancel task','stop opendive','stopwatch','can you read the notes','request received review the approval prompt','start now','continue task','do not stop now','the phrase is cancel task')
try{
  for($k=0;$k -lt 3;$k++){
    $s.SelectVoice($voices[$k % $voices.Count]);$s.Rate=$k-1
    for($i=0;$i -lt $phrases.Count;$i++){
      $path=Join-Path $root ('v{0}-p{1}.wav' -f $k,$i)
      $s.SetOutputToWaveFile($path,$fmt);$s.Speak($phrases[$i]);$s.SetOutputToNull()
    }
  }
}finally{$s.Dispose()}
Write-Output "Generated $($phrases.Count*3) synthetic clips in $root"
