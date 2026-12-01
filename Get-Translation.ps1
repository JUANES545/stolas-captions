$ErrorActionPreference = 'Stop'
$out = Join-Path $PSScriptRoot 'portable-streaming\translation'
$licenses = Join-Path $PSScriptRoot 'portable-streaming\licenses'
foreach ($dir in $out,$licenses) { [void][IO.Directory]::CreateDirectory($dir) }
function Fetch($url, $dest, $sha) {
    if (!(Test-Path -LiteralPath $dest)) {
        curl.exe -fsSL --retry 2 -o "$dest.part" $url
        if ($LASTEXITCODE -or (Get-FileHash "$dest.part").Hash -ne $sha) { throw "Download failed: $url" }
        Move-Item -LiteralPath "$dest.part" -Destination $dest
    } elseif ((Get-FileHash $dest).Hash -ne $sha) { throw "Unexpected checksum: $dest" }
}
$weights = @{
    esen = '09576f06d0ad805e6851defdd63434840729c3bcc5cf19db732f00298dcdb5d9'
    enes = 'a7203a8f8e9daea85698d5912f25cca6fecae3e4097b188a0c31ed2d58e13c61'
}
foreach ($pair in $weights.Keys) {
    $sha = $weights[$pair]
    $prefix = "$pair.student.tiny11"
    $file = "$prefix.v1.$($sha.Substring(0,16)).tar.gz"
    $archive = "$PSScriptRoot\target\$file"
    Fetch "https://data.statmt.org/bergamot/models/esen/$file" $archive $sha
    tar -xf $archive -C $out "$prefix/model.intgemm.alphas.bin" "$prefix/lex.s2t.bin" "$prefix/vocab.esen.spm" "$prefix/catalog-entry.yml"
    if ($LASTEXITCODE) { throw "Cannot extract $file" }
}
Fetch 'https://nodejs.org/dist/v22.23.2/win-x64/node.exe' "$out\node.exe" '0d0f5e39f9f3d9587bc19f73eab3c2c9c4903fd02d6dbf9c853dd81b3d95fad4'
$archive = Join-Path $PSScriptRoot 'target\bergamot.tgz'
Fetch 'https://registry.npmjs.org/@browsermt/bergamot-translator/-/bergamot-translator-0.4.9.tgz' $archive '9011be93222d839d7448ffdf00549d53ce8f541fd782ffc79779d1756397c41f'
tar -xf $archive -C $out --strip-components 2 package/worker/bergamot-translator-worker.js package/worker/bergamot-translator-worker.wasm
if ($LASTEXITCODE) { throw 'Bergamot extraction failed.' }
Copy-Item "$PSScriptRoot\translation.cjs" $out
$marian = 'https://raw.githubusercontent.com/browsermt/marian-dev/e88c1aa5d5c5622cb52c7df09fbb7c3d7f4b5b5a'
$notices = @{
    'Node-LICENSE' = 'https://raw.githubusercontent.com/nodejs/node/v22.23.2/LICENSE'
    'Bergamot-models-CC-BY-SA-4.0' = 'https://creativecommons.org/licenses/by-sa/4.0/legalcode.txt'
    'Bergamot-LICENSE' = 'https://raw.githubusercontent.com/browsermt/bergamot-translator/4917c1124e394acd8deb78100b7c81a69999ffe8/LICENSE'
    'Marian-LICENSE' = "$marian/LICENSE.md"
    'Ssplit-LICENSE' = 'https://raw.githubusercontent.com/browsermt/ssplit-cpp/49fde6df7ee9199aedb9571be800448192e3515c/LICENSE.md'
    'Intgemm-LICENSE' = 'https://raw.githubusercontent.com/kpu/intgemm/be3053515a8a04d19c6959a370eaf8b5a6eab686/LICENSE'
    'SentencePiece-LICENSE' = 'https://raw.githubusercontent.com/browsermt/sentencepiece/3ffdc0065a03cadd9d0e5e123aaf9b6ea7ffb05d/LICENSE'
    'Emscripten-LICENSE' = 'https://raw.githubusercontent.com/emscripten-core/emscripten/3.1.8/LICENSE'
}
foreach ($lib in 'CLI','cnpy','mio','pathie-cpp','spdlog','yaml-cpp') {
    $notices["Marian-$lib-LICENSE"] = "$marian/src/3rd_party/$lib/LICENSE"
}
foreach ($entry in $notices.GetEnumerator()) {
    curl.exe -fsSL --retry 2 $entry.Value -o "$licenses\$($entry.Key).txt"
    if ($LASTEXITCODE) { throw "License download failed: $($entry.Key)" }
}
