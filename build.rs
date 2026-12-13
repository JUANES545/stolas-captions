use std::{env, fs, path::PathBuf};

// Win32 .res entries: the group holds ICO directory entries referring to the
// individual images. Both MSVC and the project's MinGW LLD accept this format.
fn entry(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for v in [0xffff, kind, 0xffff, id] {
        out.extend(v.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes());
    out.extend((if kind == 0 { 0u16 } else { 0x1030 }).to_le_bytes());
    out.extend([0; 10]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

// VERSIONINFO nodes use DWORD alignment; text lengths count UTF-16 units.
fn node(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend(((value.len() / if text { 2 } else { 1 }) as u16).to_le_bytes());
    b.extend(u16::from(text).to_le_bytes());
    b.extend(wide(key));
    b.resize(b.len().next_multiple_of(4), 0);
    b.extend(value);
    for child in children {
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(child);
    }
    let n = u16::try_from(b.len()).unwrap();
    b[..2].copy_from_slice(&n.to_le_bytes());
    b
}

fn version_info() -> Vec<u8> {
    let version = env!("CARGO_PKG_VERSION");
    let v: Vec<u16> = version.split('.').map(|s| s.parse().unwrap()).collect();
    let ms = (u32::from(v[0]) << 16) | u32::from(v[1]);
    let ls = u32::from(v[2]) << 16;
    let fixed: Vec<_> = [
        0xfeef04bd, 0x10000, ms, ls, ms, ls, 0x3f, 0, 0x40004, 1, 0, 0, 0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let strings: Vec<_> = [
        ("ProductName", "Stolas Captions"),
        ("FileDescription", "Stolas Captions (legacy NWG frontend)"),
        ("InternalName", "StolasCaptionsLegacy"),
        ("OriginalFilename", "StolasCaptionsLegacy.exe"),
        ("FileVersion", version),
        ("ProductVersion", version),
    ]
    .into_iter()
    .map(|(k, v)| node(k, true, &wide(v), &[]))
    .collect();
    let table = node("040904B0", true, &[], &strings);
    let languages = node("Translation", false, &[9, 4, 0xb0, 4], &[]);
    node(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[
            node("StringFileInfo", true, &[], &[table]),
            node("VarFileInfo", true, &[], &[languages]),
        ],
    )
}

fn main() {
    // The alternate GPUI fixture crate also compiles the shared recovery module.
    println!("cargo:rustc-check-cfg=cfg(feature, values(\"fixtures\"))");
    println!("cargo:rerun-if-changed=assets/stolas/stolas.ico");
    let ico = include_bytes!("assets/stolas/stolas.ico");
    let mut res = Vec::new();
    entry(&mut res, 0, 0, &[]);
    let mut group = ico[..6].to_vec();
    for i in 0..u16::from_le_bytes([ico[4], ico[5]]) {
        let p = 6 + usize::from(i) * 16;
        let n = u32::from_le_bytes(ico[p + 8..p + 12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(ico[p + 12..p + 16].try_into().unwrap()) as usize;
        entry(&mut res, 3, i + 1, &ico[start..start + n]);
        group.extend(&ico[p..p + 12]);
        group.extend((i + 1).to_le_bytes());
    }
    entry(&mut res, 14, 1, &group);
    entry(&mut res, 16, 1, &version_info());
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("stolas.res");
    fs::write(&path, res).expect("write icon resource");
    println!("cargo:rustc-link-arg={}", path.display());
}
