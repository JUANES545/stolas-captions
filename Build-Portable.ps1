param([switch]$VerifyStartup)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & .\Get-Model.ps1
    $llvm = Join-Path $env:LOCALAPPDATA 'StolasCaptions\build-tools'
    if ((rustc -vV) -contains 'host: x86_64-pc-windows-gnu') {
        $rustBin = Join-Path (rustc --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin'
        if (Test-Path (Join-Path $llvm 'llvm-dlltool.exe')) { $env:Path = "$llvm;$env:Path" }
        $env:Path = "$rustBin;$env:Path"
        # Use the same linker family for import libraries and the final PE import table.
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld'
    }
    & .\Build-ReleaseBinary.ps1
    $out = Join-Path $PSScriptRoot 'portable-streaming'
    $engine = Join-Path $out 'engine'
    [void][IO.Directory]::CreateDirectory($engine)
    $url = 'https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip'
    $zip = Join-Path $PSScriptRoot 'target\cuda-b5907.zip'
    if (!(Test-Path -LiteralPath $zip)) {
        curl.exe --fail --location --silent --show-error --output $zip $url
        if ($LASTEXITCODE) { throw 'Whisper engine download failed.' }
    }
    if ((Get-FileHash $zip).Hash -ne '34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039') {
        throw "Unexpected engine checksum. Remove $zip before retrying."
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        foreach ($entry in $archive.Entries) {
            if ($entry.Name -in 'whisper.dll','ggml.dll' -or $entry.Name -like 'ggml-*.dll' -or $entry.Name -match '^(cublas|cudart|nvrtc).*\.dll$') {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $engine $entry.Name), $true)
            }
        }
    } finally { $archive.Dispose() }
    if (!(Test-Path (Join-Path $engine 'whisper.dll'))) { throw 'The whisper.cpp library is missing.' }
    Copy-Item 'models\ggml-base.bin','target\release\StolasCaptions.exe','README.md','WHISPER-NOTICES.txt' -Destination $out
    [void][IO.Directory]::CreateDirectory((Join-Path $out 'licenses'))
    Copy-Item 'assets\fonts\Manrope-OFL.txt' (Join-Path $out 'licenses')
    Copy-Item 'assets\SiriWave-MIT.txt' (Join-Path $out 'licenses')
    Copy-Item 'docs\third-party.md' (Join-Path $out 'licenses')
    [void][IO.Directory]::CreateDirectory((Join-Path $out 'docs\media'))
    Copy-Item 'docs\install.md','docs\technical.md','docs\third-party.md' (Join-Path $out 'docs')
    Copy-Item 'docs\media\stolas-captions-poster.jpg' (Join-Path $out 'docs\media')
    & .\Get-Translation.ps1
    $vad = Join-Path $out 'ggml-silero-v6.2.0.bin'
    if (!(Test-Path $vad)) {
        curl.exe -fsSL --retry 2 'https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v6.2.0.bin' -o "$vad.part"
        if ($LASTEXITCODE) { throw 'Speech detector download failed.' }
        Move-Item "$vad.part" $vad
    }
    if ((Get-FileHash $vad).Hash -ne '2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987') { throw 'Unexpected Silero checksum.' }
    curl.exe -fsSL --retry 2 'https://raw.githubusercontent.com/snakers4/silero-vad/v6.2/LICENSE' -o "$out\licenses\Silero-MIT.txt"
    if ($LASTEXITCODE) { throw 'Speech detector license download failed.' }
    $exe = Join-Path $out 'StolasCaptions.exe'
    if ($VerifyStartup) {
        $app = Start-Process -FilePath $exe -WorkingDirectory $out -PassThru
        try {
            $timeout = [Diagnostics.Stopwatch]::StartNew()
            do {
                $app.Refresh()
                if ($app.HasExited) { throw "Stolas Captions exited during startup: $($app.ExitCode)" }
                if ($app.MainWindowHandle -ne 0 -and $app.MainWindowTitle -eq 'Stolas Captions' -and $app.Responding) { break }
                if ($timeout.Elapsed.TotalSeconds -ge 15) { throw 'No responsive Stolas Captions window appeared.' }
                Start-Sleep -Milliseconds 100
            } while ($true)
            if (!$app.CloseMainWindow() -or !$app.WaitForExit(5000) -or $app.ExitCode -ne 0) { throw 'The main window did not close normally.' }
            Write-Output 'Startup verified: responsive main window, clean exit, no capture started.'
        } finally {
            if (!$app.HasExited) { Stop-Process -Id $app.Id }
            $app.Dispose()
        }
    }
    Write-Output $exe
} finally { Pop-Location }
