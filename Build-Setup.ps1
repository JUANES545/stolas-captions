$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & .\Build-Portable.ps1
    $out = Join-Path $PSScriptRoot 'portable-streaming\licenses'
    [void][IO.Directory]::CreateDirectory($out)
    Invoke-WebRequest 'https://docs.nvidia.com/cuda/archive/12.4.0/eula/index.html' -OutFile (Join-Path $out 'NVIDIA-CUDA-12.4.html')
    $metadata = cargo metadata --format-version 1 --locked
    if ($LASTEXITCODE) { throw 'Cargo metadata failed.' }
    $packages = ($metadata | ConvertFrom-Json).packages
    $notices = foreach ($p in $packages | Where-Object source) {
        "$($p.name) $($p.version) | $($p.license) | $($p.repository)"
        $files = @(Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object Name -Match '^(COPYING|LICEN[CS]E|NOTICE)')
        if ($files.Count) {
            foreach ($file in $files) { [IO.File]::ReadAllText($file.FullName) }
        } elseif ($p.name -like 'winapi-*') {
            $winapi = $packages | Where-Object name -eq 'winapi'
            [IO.File]::ReadAllText((Join-Path (Split-Path $winapi.manifest_path) 'LICENSE-MIT'))
        } else {
            $repo = switch ($p.name) {
                'native-windows-gui' {'gabdube/native-windows-gui'}
                'native-windows-derive' {'gabdube/native-windows-gui'}
                'newline-converter' {'spitfire05/rnc'}
                default { throw "Missing license file for $($p.name)" }
            }
            $rev = if ($repo -eq 'gabdube/native-windows-gui') { '9a72f0fc727c3f03e1c9956ece45ed574b3ec009' } else { 'd483abc9c2575232e1ae61ec144fca778a3d918b' }
            (Invoke-WebRequest "https://raw.githubusercontent.com/$repo/$rev/LICENSE").Content
        }
        ''
    }
    $notices | Set-Content -Encoding utf8 (Join-Path $out 'Rust-dependencies.txt')
    $compiler = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    $compilerPath = if ($compiler) { $compiler.Source } else { Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe' }
    if (!(Test-Path -LiteralPath $compilerPath)) { throw 'Install Inno Setup 6 or add ISCC.exe to PATH.' }
    & $compilerPath /Q installer\WindowTranscriber.iss
    if ($LASTEXITCODE) { throw 'Installer compilation failed.' }
    Write-Output (Resolve-Path 'dist\WindowTranscriber-Umbral-Personal-Setup.exe').Path
} finally { Pop-Location }
