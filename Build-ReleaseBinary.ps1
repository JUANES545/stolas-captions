$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location $PSScriptRoot
try {
    python -B gpui\prepare_refs.py
    cargo fetch --locked --target x86_64-pc-windows-gnu --manifest-path gpui\Cargo.toml
    pwsh -NoProfile -File experiments\gpui-pilot\Build-Pilot.ps1 -Transcript -Profile release
    $exe = Get-Item .ai-refs\probe\target\release\StolasCaptions.exe
    if ($exe.VersionInfo.OriginalFilename -cne 'StolasCaptions.exe' -or
        $exe.VersionInfo.ProductName -cne 'Stolas Captions' -or
        $exe.VersionInfo.ProductVersion -cne '0.18.0') { throw 'Official PE identity mismatch.' }
    $bytes = [IO.File]::ReadAllBytes($exe.FullName)
    foreach ($encoding in [Text.Encoding]::ASCII,[Text.Encoding]::Unicode) {
        if ($encoding.GetString($bytes) -match '(?i)[a-z]:[\\/]users[\\/][^\\/\s]+[\\/]') {
            throw 'Windows profile path remains in the binary; do not distribute.'
        }
    }
    $dir = New-Item -ItemType Directory -Force target\release
    Copy-Item -LiteralPath .ai-refs\probe\target\release\StolasCaptions.exe -Destination $dir.FullName
} finally { Pop-Location }
