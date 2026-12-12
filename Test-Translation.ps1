$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
$previous = $env:STOLAS_TEST_PCM
$fixtures = Join-Path "$PSScriptRoot\target" ("translation-" + [Guid]::NewGuid().ToString('N'))
try {
    [void][IO.Directory]::CreateDirectory($fixtures)
    $env:STOLAS_TEST_PCM = $fixtures
    Add-Type -AssemblyName System.Speech
    $voice = [System.Speech.Synthesis.SpeechSynthesizer]::new()
    $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000, 'Sixteen', 'Mono')
    try {
        foreach ($sample in @(
            @('en','en-US','The blue train arrives tomorrow morning at the station.'),
            @('es','es-ES','El tren azul llega a la estación mañana por la mañana.')
        )) {
            $v = $voice.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -eq $sample[1] } | Select-Object -First 1
            if (!$v) { throw "Missing local synthetic voice: $($sample[1])" }
            $voice.SelectVoice($v.VoiceInfo.Name)
            $stream = [IO.File]::Create("$fixtures\$($sample[0]).pcm")
            try {
                $voice.SetOutputToAudioStream($stream, $format)
                $voice.Speak($sample[2])
            } finally { $voice.SetOutputToNull(); $stream.Dispose() }
        }
    } finally { $voice.Dispose() }
    if ((rustc -vV) -contains 'host: x86_64-pc-windows-gnu') {
        $env:Path = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin;$env:LOCALAPPDATA\StolasCaptions\build-tools;$env:Path"
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld'
    }
    cargo test -p stolas-captions-nwg --release --locked --test local_translation -- --ignored --nocapture
    if ($LASTEXITCODE) { throw 'Synthetic translation test failed.' }
    cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy -- --ignored --exact hold_to_type::tests::held_span_decodes_before_synthetic_release
    if ($LASTEXITCODE) { throw 'Synthetic held-draft test failed.' }
    cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy -- floating_captions::
    if ($LASTEXITCODE) { throw 'Offscreen caption tests failed.' }
    cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy -- --ignored --exact backlog_ui_tests::stop_drops_late_captions_but_keeps_final_transcript
    if ($LASTEXITCODE) { throw 'Private-desktop Stop test failed.' }
    $appData = $env:LOCALAPPDATA
    try {
        $env:LOCALAPPDATA = $fixtures
        cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy -- --ignored --exact backlog_ui_tests::spoken_language_keyboard_and_persistence
        if ($LASTEXITCODE) { throw 'Private-desktop language preference test failed.' }
        cargo test -p stolas-captions-nwg --release --locked --bin StolasCaptionsLegacy -- --ignored --exact backlog_ui_tests::startup_registers_saved_binding_without_capture_or_global_input
        if ($LASTEXITCODE) { throw 'Automatic shortcut registration test failed.' }
    } finally { $env:LOCALAPPDATA = $appData }
} finally {
    $env:STOLAS_TEST_PCM = $previous
    foreach ($name in 'en.pcm','es.pcm') { [IO.File]::Delete((Join-Path $fixtures $name)) }
    $settings = Join-Path $fixtures 'StolasCaptions'
    if ([IO.Directory]::Exists($settings)) {
        [IO.File]::Delete((Join-Path $settings 'spoken-language.txt'))
        [IO.File]::Delete((Join-Path $settings 'hold-shortcut.txt'))
        [IO.File]::Delete((Join-Path $settings 'dictation-mode.txt'))
        [IO.File]::Delete((Join-Path $settings 'phrase-start.txt'))
        [IO.File]::Delete((Join-Path $settings 'shortcut-sounds.txt'))
        [IO.File]::Delete((Join-Path $settings 'shortcut-source.txt'))
        [IO.File]::Delete((Join-Path $settings 'indicator.txt'))
        [IO.Directory]::Delete($settings)
    }
    if ([IO.Directory]::Exists($fixtures)) { [IO.Directory]::Delete($fixtures) }
    Pop-Location
}
