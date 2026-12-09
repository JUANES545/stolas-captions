$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
$previous = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $flags = if ($previous) { @($previous.Split([char]31)) } else { @() }
    if ((rustc -vV) -contains 'host: x86_64-pc-windows-gnu') {
        $env:Path = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin;$env:LOCALAPPDATA\StolasCaptions\build-tools;$env:Path"
        $flags += '-C','dlltool=llvm-dlltool.exe','-C','linker=rust-lld.exe','-C','linker-flavor=ld.lld'
    }
    # Rust panic locations can embed paths from dependencies as well as this checkout.
    $flags += '-C','strip=symbols',"--remap-path-prefix=$env:USERPROFILE=/build/home",
              "--remap-path-prefix=$PSScriptRoot=/build/stolas",
              "--remap-path-prefix=$(rustc --print sysroot)=/build/rust"
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Release binary build failed.' }
    $bytes=[IO.File]::ReadAllBytes("$PSScriptRoot\target\release\StolasCaptions.exe")
    foreach($encoding in [Text.Encoding]::ASCII,[Text.Encoding]::Unicode) {
        if ($encoding.GetString($bytes) -match '(?i)[a-z]:[\\/]users[\\/][^\\/\s]+[\\/]') {
            throw 'Windows profile path remains in the binary; do not distribute.'
        }
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$previous
    Pop-Location
}
