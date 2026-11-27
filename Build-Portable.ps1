$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & .\Get-Model.ps1
    $llvm = Join-Path $env:LOCALAPPDATA 'WindowTranscriber\build-tools'
    if (Test-Path (Join-Path $llvm 'llvm-dlltool.exe')) {
        $env:Path = "$llvm;$env:Path"
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = '-C dlltool=llvm-dlltool.exe'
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
    Write-Output (Join-Path $out 'WindowTranscriber.exe')
} finally { Pop-Location }
