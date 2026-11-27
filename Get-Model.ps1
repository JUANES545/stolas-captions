$ErrorActionPreference = 'Stop'
$directory = Join-Path $PSScriptRoot 'models'
[void][System.IO.Directory]::CreateDirectory($directory)
$model = Join-Path $directory 'ggml-base.bin'
$hash = '60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe'
if (Test-Path -LiteralPath $model) {
    if ((Get-FileHash -LiteralPath $model).Hash -ne $hash) { throw "Unexpected model checksum: $model" }
    return
}
$temp = Join-Path $directory ([System.IO.Path]::GetRandomFileName())
try {
    curl.exe --fail --location --silent --show-error --output $temp 'https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin'
    if ($LASTEXITCODE -ne 0) { throw 'Model download failed.' }
    if ((Get-FileHash -LiteralPath $temp).Hash -ne $hash) { throw 'Model download failed checksum verification.' }
    [System.IO.File]::Move($temp, $model)
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
}
