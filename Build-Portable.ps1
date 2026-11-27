param([switch]$VerifyStartup)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & .\Get-Model.ps1
    $llvm = Join-Path $env:LOCALAPPDATA 'WindowTranscriber\build-tools'
    if ((rustc -vV) -contains 'host: x86_64-pc-windows-gnu') {
        $rustBin = Join-Path (rustc --print sysroot) 'lib\rustlib\x86_64-pc-windows-gnu\bin'
        if (Test-Path (Join-Path $llvm 'llvm-dlltool.exe')) { $env:Path = "$llvm;$env:Path" }
        $env:Path = "$rustBin;$env:Path"
        # Use the same linker family for import libraries and the final PE import table.
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld'
    }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Cargo Release build failed.' }
    $out = Join-Path $PSScriptRoot 'portable'
    $engine = Join-Path $out 'engine'
    [void][IO.Directory]::CreateDirectory($engine)
    $url = 'https://github.com/ggml-org/whisper.cpp/releases/download/v1.9.2/whisper-bin-x64.zip'
    $zip = Join-Path $PSScriptRoot 'target\whisper-bin-x64-1.9.2.zip'
    if (!(Test-Path -LiteralPath $zip)) {
        curl.exe --fail --location --silent --show-error --output $zip $url
        if ($LASTEXITCODE) { throw 'Whisper engine download failed.' }
    }
    if ((Get-FileHash $zip).Hash -ne '49dcc16de826f20bd53d44f947a1ae49dfa81f86cad67a64d80820cb192d674a') {
        throw "Unexpected engine checksum. Remove $zip before retrying."
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        foreach ($entry in $archive.Entries) {
            if ($entry.Name -in 'whisper-cli.exe','whisper.dll','ggml.dll' -or $entry.Name -like 'ggml-*.dll') {
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $engine $entry.Name), $true)
            }
        }
    } finally { $archive.Dispose() }
    if (!(Test-Path (Join-Path $engine 'whisper-cli.exe'))) { throw 'The whisper.cpp CLI is missing.' }
    Copy-Item 'models\ggml-base.bin','target\release\WindowTranscriber.exe','README.md','WHISPER-NOTICES.txt' -Destination $out
    $exe = Join-Path $out 'WindowTranscriber.exe'
    if ($VerifyStartup) {
        $app = Start-Process -FilePath $exe -WorkingDirectory $out -PassThru
        try {
            $timeout = [Diagnostics.Stopwatch]::StartNew()
            do {
                $app.Refresh()
                if ($app.HasExited) { throw "Window Transcriber exited during startup: $($app.ExitCode)" }
                if ($app.MainWindowHandle -ne 0 -and $app.MainWindowTitle -eq 'Window Transcriber' -and $app.Responding) { break }
                if ($timeout.Elapsed.TotalSeconds -ge 15) { throw 'No responsive Window Transcriber window appeared.' }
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
