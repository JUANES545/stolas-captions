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
fn main() {
    println!("cargo:rerun-if-changed=assets/umbral/umbral.ico");
    let ico = include_bytes!("assets/umbral/umbral.ico");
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
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("umbral.res");
    fs::write(&path, res).expect("write icon resource");
    println!("cargo:rustc-link-arg={}", path.display());
}
