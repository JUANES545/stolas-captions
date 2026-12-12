#include <windows.h>
#include <d3dcompiler.h>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <filesystem>
#include <iterator>
#include <string>

int wmain(int argc, wchar_t **argv) {
    if (argc != 4 || (wcscmp(argv[3], L"debug") && wcscmp(argv[3], L"release"))) return 2;
    HMODULE dll = LoadLibraryExW(L"d3dcompiler_47.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dll) return 3;
    auto compile = reinterpret_cast<decltype(&D3DCompile)>(GetProcAddress(dll, "D3DCompile"));
    auto save = reinterpret_cast<decltype(&D3DWriteBlobToFile)>(GetProcAddress(dll, "D3DWriteBlobToFile"));
    auto strip = reinterpret_cast<decltype(&D3DStripShader)>(GetProcAddress(dll, "D3DStripShader"));
    if (!compile || !save || !strip) return 4;
    std::ifstream input(std::filesystem::path(argv[1]), std::ios::binary);
    if (!input) return 8;
    const std::string source(std::istreambuf_iterator<char>(input), {});
    UINT flags = wcscmp(argv[3], L"debug") == 0 ? D3DCOMPILE_DEBUG | D3DCOMPILE_SKIP_OPTIMIZATION : D3DCOMPILE_OPTIMIZATION_LEVEL3;
    const char *modules[] = {"quad","opaque_quad","shadow","path_tile","underline","monochrome_sprite","subpixel_sprite","polychrome_sprite"};
    for (auto module : modules) for (int i = 0; i < 2; ++i) {
        char entry[64];
        snprintf(entry, sizeof(entry), "%s_%s", module, i ? "fragment" : "vertex");
        ID3DBlob *code = nullptr, *errors = nullptr;
        auto hr = compile(source.data(), source.size(), "shaders.hlsl", nullptr, nullptr, entry, i ? "ps_4_1" : "vs_4_1", flags, 0, &code, &errors);
        if (errors) { fwrite(errors->GetBufferPointer(), 1, errors->GetBufferSize(), stderr); errors->Release(); }
        if (FAILED(hr) || !code || code->GetBufferSize() < 32 || memcmp(code->GetBufferPointer(), "DXBC", 4)) {
            fprintf(stderr, "%s: HRESULT %08lx\n", entry, static_cast<unsigned long>(hr)); return 5;
        }
        wchar_t path[32768];
        if (swprintf(path, 32768, L"%ls\\%hs_%ls.cso", argv[2], module, i ? L"ps" : L"vs") < 0) return 6;
        ID3DBlob *clean = nullptr;
        hr = strip(code->GetBufferPointer(), code->GetBufferSize(), D3DCOMPILER_STRIP_DEBUG_INFO | D3DCOMPILER_STRIP_PRIVATE_DATA, &clean);
        code->Release();
        if (FAILED(hr) || !clean) return 9;
        hr = save(clean, path, TRUE);
        clean->Release();
        if (FAILED(hr)) return 7;
    }
    return 0;
}
