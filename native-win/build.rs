//! Generate the exact same Win32 resources under MSVC and cross-compiling with Zig.
//! The linker reads the standard .res format; no downloaded prebuilt object or RC required.
use std::{env, fs, path::PathBuf};

fn word(out: &mut Vec<u8>, x: u16) {
    out.extend(x.to_le_bytes())
}
fn dword(out: &mut Vec<u8>, x: u32) {
    out.extend(x.to_le_bytes())
}
fn align(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0)
    }
}
fn string(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    dword(out, data.len() as u32);
    dword(out, 32);
    for v in [0xffff, kind, 0xffff, id] {
        word(out, v)
    }
    dword(out, 0);
    let has = kind != 0;
    word(out, if has { 0x1030 } else { 0 });
    word(out, if has && kind != 24 { 0x0409 } else { 0 });
    dword(out, 0);
    dword(out, 0);
    out.extend(data);
    align(out);
}

fn block(name: &str, text: bool, val: &[u8], children: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = vec![];
    word(&mut out, 0);
    word(&mut out, (val.len() / if text { 2 } else { 1 }) as u16);
    word(&mut out, text as u16);
    out.extend(string(name));
    align(&mut out);
    out.extend(val);
    for c in children {
        align(&mut out);
        out.extend(c)
    }
    let n = u16::try_from(out.len()).unwrap();
    out[..2].copy_from_slice(&n.to_le_bytes());
    out
}
fn version(v: &str) -> Vec<u8> {
    let p: Vec<u32> = v
        .split('.')
        .map(|x| x.parse::<u16>().unwrap() as u32)
        .collect();
    let (ms, ls) = ((p[0] << 16) | p[1], p[2] << 16);
    let fixed: Vec<u8> = [
        0xfeef04bd, 0x10000, ms, ls, ms, ls, 0x3f, 0, 0x40004, 1, 0, 0, 0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let fields = [
        ("FileDescription", "Translator Rust"),
        ("FileVersion", v),
        ("InternalName", "translator-win"),
        ("OriginalFilename", "translator-rs.exe"),
        ("ProductName", "Translator Rust"),
        ("ProductVersion", v),
        ("Comments", env!("CARGO_PKG_REPOSITORY")),
    ]
    .into_iter()
    .map(|(k, val)| block(k, true, &string(val), vec![]))
    .collect();
    block(
        "VS_VERSION_INFO",
        false,
        &fixed,
        vec![
            block(
                "StringFileInfo",
                true,
                &[],
                vec![block("040904B0", true, &[], fields)],
            ),
            block(
                "VarFileInfo",
                true,
                &[],
                vec![block("Translation", false, &[9, 4, 0xb0, 4], vec![])],
            ),
        ],
    )
}
fn main() {
    println!("cargo:rerun-if-changed=../native-common/assets/icon.ico");
    println!("cargo:rerun-if-changed=application.manifest");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = vec![];
    resource(&mut res, 0, 0, &[]);
    let ico = include_bytes!("../native-common/assets/icon.ico");
    let n = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for i in 0..n {
        let j = 6 + 16 * usize::from(i);
        let size = u32::from_le_bytes(ico[j + 8..j + 12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(ico[j + 12..j + 16].try_into().unwrap()) as usize;
        resource(&mut res, 3, i + 1, &ico[start..start + size]);
        group.extend(&ico[j..j + 12]);
        word(&mut group, i + 1);
    }
    resource(&mut res, 14, 1, &group);
    let v = env!("CARGO_PKG_VERSION");
    resource(&mut res, 16, 1, &version(v));
    let manifest = include_str!("application.manifest").replace("@VERSION@", v);
    resource(&mut res, 24, 1, manifest.as_bytes());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("translator.res");
    fs::write(&out, res).unwrap();
    // GNU ld needs a COFF .o; MSVC and lld-link (including Zig) consume .res directly.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu")
        && env::var_os("TRANSLATOR_WINDRES").is_some()
    {
        let obj = out.with_extension("o");
        let mut rc = std::process::Command::new(env::var_os("TRANSLATOR_WINDRES").unwrap());
        assert!(rc
            .arg("-J")
            .arg("res")
            .arg("-O")
            .arg("coff")
            .arg(&out)
            .arg(&obj)
            .status()
            .unwrap()
            .success());
        println!("cargo:rustc-link-arg={}", obj.display());
    } else {
        println!("cargo:rustc-link-arg={}", out.display())
    }
    println!("cargo:rerun-if-env-changed=TRANSLATOR_WINDRES");
}
