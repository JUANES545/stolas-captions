$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $env:STOLAS_DEMO_DIR = "$PWD\target\demo"
    $env:STOLAS_TEST_PCM = $env:STOLAS_DEMO_DIR
    $env:STOLAS_TOGGLE_PCM = "$env:STOLAS_DEMO_DIR\short.pcm"
    $env:STOLAS_DEMO_SOURCE = '1'
    $env:PYTHONDONTWRITEBYTECODE = '1'
    [void][IO.Directory]::CreateDirectory($env:STOLAS_DEMO_DIR)
    Add-Type -AssemblyName System.Speech
    $voice = [System.Speech.Synthesis.SpeechSynthesizer]::new()
    $fmt = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,'Sixteen','Mono')
    try {
        foreach ($sample in @(
            @('en','en-US','The blue train arrives tomorrow morning at the station.'),
            @('es','es-ES','El tren azul llega a la estación mañana por la mañana.'),
            @('short','es-ES','El café está aquí.')
        )) {
            $v = $voice.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -eq $sample[1] } | Select-Object -First 1
            if (!$v) { throw "Missing installed synthetic voice: $($sample[1])" }
            $voice.SelectVoice($v.VoiceInfo.Name)
            $stream = [IO.File]::Create("$env:STOLAS_DEMO_DIR\$($sample[0]).pcm")
            try { $voice.SetOutputToAudioStream($stream,$fmt); $voice.Speak($sample[2]) }
            finally { $voice.SetOutputToNull(); $stream.Dispose() }
        }
    } finally { $voice.Dispose() }
    & .\experiments\gpui-pilot\Build-Pilot.ps1 -Transcript -Fixtures
    $env:PICKER_SCENE = '1'
    $env:PICKER_COUNT = '3'
    python -B gpui\private_picker.py "$PWD\.ai-refs\probe\target\debug\StolasCaptions.exe" "$env:STOLAS_DEMO_DIR\station"
    if ($LASTEXITCODE) { throw 'Private source picker capture failed.' }
    cargo test -p stolas-captions-nwg --release --locked --test local_translation -- --ignored --exact synthetic_speech_and_latest_revision
    if ($LASTEXITCODE) { throw 'Offline speech/translation verification failed.' }
    cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy -- --ignored --exact floating_captions::renderer::tests::release_caption_frame
    if ($LASTEXITCODE -or !(Test-Path "$env:STOLAS_DEMO_DIR\bilingual.rgba")) { throw 'Native caption capture failed.' }
    $log = cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy --no-run --message-format=json
    if ($LASTEXITCODE) { throw 'Private editor fixture build failed.' }
    $runner = ($log | ForEach-Object {$_ | ConvertFrom-Json} | Where-Object {$_.executable -and $_.profile.test}).executable
    python tools\private_richedit.py $runner
    if ($LASTEXITCODE) { throw 'RichEdit did not confirm insertion.' }
    python tools\render_trailer.py
    if ($LASTEXITCODE) { throw 'Film render failed.' }
} finally { Pop-Location }
