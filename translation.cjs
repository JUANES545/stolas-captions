'use strict';
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { createInterface } = require('node:readline');
const { runInNewContext } = require('node:vm');

async function main(pair) {
  if (!['esen', 'enes'].includes(pair)) throw Error('Unsupported language pair');
  const read = name => readFileSync(join(__dirname, name));
  const wasm = new WebAssembly.Module(read('bergamot-translator-worker.wasm'));
  const M = {};
  const imports = {};
  for (const { module, name } of WebAssembly.Module.imports(wasm)) {
    if (module === 'wasm_gemm') {
      const fallback = name.replace(/_([a-z])/g, (_, c) => c.toUpperCase()) + 'Fallback';
      imports[name] = (...args) => M.asm[fallback](...args);
    }
  }
  M.instantiateWasm = (env, accept) => {
    const instance = new WebAssembly.Instance(wasm, { ...env, wasm_gemm: imports });
    accept(instance);
    return instance.exports;
  };
  // The glue receives no fetch, filesystem, process, or network APIs.
  runInNewContext(read('bergamot-translator-worker.js').toString(), {
    Module: M, WebAssembly, TextDecoder, TextEncoder, console: { log() {}, warn() {}, error() {} },
  });
  function memory(file, alignment) {
    const bytes = read(join(`${pair}.student.tiny11`, file));
    const m = new M.AlignedMemory(bytes.length, alignment);
    m.getByteArrayView().set(bytes);
    return m;
  }
  const vocabs = new M.AlignedMemoryList();
  vocabs.push_back(memory('vocab.esen.spm', 64));
  const config = 'beam-size: 1\nnormalize: 1\ncpu-threads: 0\ngemm-precision: int8shiftAlphaAll\nskip-cost: true\nalignment: soft\nquiet: true\nmax-length-break: 128\nmini-batch-words: 1024\nworkspace: 128\nmax-length-factor: 2.0';
  const model = new M.TranslationModel(config, memory('model.intgemm.alphas.bin', 256),
    memory('lex.s2t.bin', 64), vocabs, null);
  const service = new M.BlockingService({ cacheSize: 0 });
  const options = new M.VectorResponseOptions();
  options.push_back({ qualityScores: false, alignment: false, html: false });
  for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
    const input = new M.VectorString();
    input.push_back(line);
    const result = service.translate(model, input, options);
    const response = result.get(0);
    const text = response.getTranslatedText().replace(/[\r\n]+/g, ' ').trim();
    if (!text) throw Error('Empty model output');
    process.stdout.write('OK\t' + text + '\n');
    response.delete();
    result.delete();
    input.delete();
  }
}
main(process.argv[2]).catch(e => {
  // Do not echo model exceptions (which could contain subtitle text).
  process.stdout.write('ERR\t' + (e.code === 'ENOENT' ? 'Translation model missing' : 'Local translation engine failed') + '\n');
  process.exitCode = 1;
});
