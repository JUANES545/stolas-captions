param([string]$Runtime)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location $PSScriptRoot
try {
    if ($Runtime) {
        & .\Build-ReleaseBinary.ps1
    } else {
        & .\Build-Portable.ps1
        $Runtime = (Resolve-Path portable-streaming).Path
    }
    python -B gpui\installer\prepare.py $Runtime --compile
} finally { Pop-Location }
