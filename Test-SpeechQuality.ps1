$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $dir = "$PSScriptRoot\target\speech-bench"
    [void][IO.Directory]::CreateDirectory($dir)
    $base = git show a456df383087bba8b527d15aa7bc000c78caeca4:src/engine.rs
    if ($LASTEXITCODE) { throw 'Missing 0.8.0 comparison revision' }
    $env:STOLAS_BASELINE_ENGINE = "$dir\baseline.rs"
    [IO.File]::WriteAllLines($env:STOLAS_BASELINE_ENGINE, [string[]]$base)
    Add-Type -AssemblyName System.Speech
    $s = [System.Speech.Synthesis.SpeechSynthesizer]::new()
    $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(16000,'Sixteen','Mono')
    $rows = @()
    try {
        foreach ($sample in @(
            @('conversation','es-ES','Bueno, mañana nos vemos en la estación.'),
            @('mixed','es-ES','El equipo de marketing prepara el software para mañana.'),
            @('repeat','es-ES','Sí, sí, quiero repetir la misma pregunta.'),
            @('soft','es-ES','Necesito ayuda con el tren.'),
            @('short','es-ES','Gracias.'),
            @('soft-short','es-ES','Vale.'),
            @('switch','en-US','The blue train arrives tomorrow morning.'),
            @('english','en-US','Please open the window before the meeting.'),
            @('return','es-ES','Ahora volvemos a hablar en español.'),
            @('hiss','es-ES','Bueno, seguimos con la reunión.')
        )) {
            $id,$culture,$text=$sample
            $voice=$s.GetInstalledVoices()|Where-Object {$_.Enabled -and $_.VoiceInfo.Culture.Name -eq $culture}|Select-Object -First 1
            if (!$voice) { throw "Local synthetic voice unavailable: $culture" }
            $s.SelectVoice($voice.VoiceInfo.Name)
            $file=[IO.File]::Create("$dir\$id.pcm")
            try { $s.SetOutputToAudioStream($file,$format); $s.Speak($text) } finally { $s.SetOutputToNull();$file.Dispose() }
            $rows += "$id`t$text"
        }
    } finally {$s.Dispose()}
    foreach ($id in 'silence','tone','noise') {$rows += "$id`t"}
    [IO.File]::WriteAllLines("$dir\index.tsv",[string[]]$rows)
    @'
from array import array
from pathlib import Path
import math,random,sys
d=Path(sys.argv[1])
r=random.Random(501)
for name in ['soft','soft-short','hiss']:
    f=d/(name+'.pcm'); x=array('h'); x.frombytes(f.read_bytes())
    f.write_bytes(array('h',(round(i*.035) if name!='hiss' else max(-32768,min(32767,i+r.randint(-160,160))) for i in x)).tobytes())
for name in ['tone','silence','noise']:
    def sample(i):
        if name=='silence':return 0
        if name=='noise':return r.randint(-190,190)
        t=i/16000
        return int(3000*math.exp(-5*t)*math.sin(2*math.pi*(740 if t<.24 else 990)*t))
    (d/(name+'.pcm')).write_bytes(array('h',(sample(i) for i in range(32000))).tobytes())
'@ | python - $dir
    if ($LASTEXITCODE) { throw 'Fixture generation failed' }
    $env:Path = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin;$env:LOCALAPPDATA\StolasCaptions\build-tools;$env:Path"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld'
    # Use Cargo's actual release artifacts, not arbitrary DLLs from PATH.
    $log = cargo build -p stolas-captions-nwg --release --locked --message-format=json
    if($LASTEXITCODE){throw 'Build failed'}
    $deps = $log|ForEach-Object { $_ | ConvertFrom-Json }|Where-Object reason -eq 'compiler-artifact'
    $ext = foreach($lib in 'anyhow','libloading') {
        $rlib = @($deps|Where-Object {$_.target.name -eq $lib}|ForEach-Object filenames|Where-Object {$_ -like '*.rlib'})[0]
        if (!$rlib) {throw "Missing $lib artifact"}
        '--extern'; "$lib=$rlib"
    }
    $paths = foreach ($folder in ($deps|ForEach-Object filenames|Where-Object {$_ -like '*.rlib'}|ForEach-Object {Split-Path $_}|Sort-Object -Unique)) { '-L'; "dependency=$folder" }
    rustc --edition 2024 -O -C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld @ext @paths tools\speech_bench.rs -o "$dir\bench.exe"
    if ($LASTEXITCODE) {throw 'Could not compile file-only comparison driver'}
    $results = foreach ($mode in 'base','policy','vad','vad','policy','base') {
        & "$dir\bench.exe" "$PSScriptRoot\portable-streaming" $dir $mode
        if ($LASTEXITCODE) {throw "Benchmark failed: $mode"}
    }
    $results | Set-Content -Encoding utf8 "$dir\results.tsv"
    python tools\speech_metrics.py "$dir\results.tsv"
    if ($LASTEXITCODE) {throw 'Cannot summarize speech-quality results'}
} finally { Pop-Location }
