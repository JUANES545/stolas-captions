param([ValidateSet('debug','release')][string]$Profile = 'debug', [switch]$Transcript, [switch]$Fixtures)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$refs = (Resolve-Path "$PSScriptRoot\..\..\.ai-refs").Path
$kit = Join-Path $refs 'gpui-kit'
if ((git -C $kit rev-parse HEAD) -ne '5e6fdb4bd721185b574735f66b1cba4386707f07' -or
    (git -C $kit status --porcelain)) { throw 'Expected the clean pinned GPUI Kit checkout.' }
$bin = (Resolve-Path "$refs\tools\llvm-mingw-20261202-ucrt-x86_64\bin").Path
if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-gnu') { throw 'Expected a native Windows GNU host.' }
$out = (New-Item -ItemType Directory -Force "$refs\pilot-shaders\$Profile").FullName
$names = @('PATH','CARGO_ENCODED_RUSTFLAGS','CARGO_TARGET_DIR','GPUI_SHADERS_DIR','RC_x86_64_pc_windows_gnu','MINGW_CHOST')
$old = @{}
foreach ($key in $names) { $old[$key] = [Environment]::GetEnvironmentVariable($key) }
Push-Location $PSScriptRoot
try {
    $env:PATH = "$bin;$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin;$env:PATH"
    $env:RC_x86_64_pc_windows_gnu = "$bin\x86_64-w64-mingw32-windres.exe"
    $env:MINGW_CHOST = 'pe-x86-64'
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C','dlltool=llvm-dlltool.exe','-C','linker=rust-lld.exe','-C','linker-flavor=ld.lld') -join [char]31
    $env:CARGO_TARGET_DIR = "$refs\probe\target"
    $env:GPUI_SHADERS_DIR = $out
    $manifest = if ($Transcript) { "$PSScriptRoot\..\..\gpui\Cargo.toml" } else { "$PSScriptRoot\Cargo.toml" }
    $metadata = cargo metadata --manifest-path $manifest --format-version 1 --locked --offline --filter-platform x86_64-pc-windows-gnu | ConvertFrom-Json
    $renderer = @($metadata.packages | Where-Object { $_.name -eq 'gpui_renderer_d3d11' -and $_.version -eq '0.3.0' })
    if ($renderer.Count -ne 1) { throw 'Expected the locked D3D11 renderer.' }
    $src = Join-Path (Split-Path $renderer[0].manifest_path) 'src\shaders.hlsl'
    if ((Get-FileHash $src).Hash -ne '2AD091DC17A94084F160656F1BEDD7FB76DBE0691E6A2908BD952CD94695B8E2') { throw 'Shader source differs from the verified release.' }
    & "$bin\x86_64-w64-mingw32-clang++.exe" -std=c++17 -municode compile_shaders.cpp -o "$out\compile_shaders.exe"
    & "$out\compile_shaders.exe" $src $out $Profile
    $cargoProfile = 'dev'
    if ($Profile -eq 'release') {
        $cargoProfile = 'release'
        $env:CARGO_ENCODED_RUSTFLAGS += [char]31 + (@('-C','strip=symbols',"--remap-path-prefix=$env:USERPROFILE=/build/home","--remap-path-prefix=$(rustc --print sysroot)=/build/rust","--remap-path-prefix=$(Resolve-Path "$PSScriptRoot\..\..")=/build/stolas") -join [char]31)
    }
    [string[]]$extra = @()
    if ($Fixtures) {
        if (!$Transcript -or $Profile -eq 'release') { throw 'Fixtures require a debug transcript build.' }
        $extra = @('--features','fixtures')
    }
    cargo build --manifest-path $manifest --offline --locked -j 4 --profile $cargoProfile @extra
} finally {
    Pop-Location
    foreach ($key in $names) { [Environment]::SetEnvironmentVariable($key, $old[$key]) }
}
