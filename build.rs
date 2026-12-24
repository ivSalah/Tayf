#[path = "src/brand_icon.rs"]
mod brand_icon;

use std::env;
use std::fs;
use std::path::PathBuf;

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

/// Builds a 32-bit Windows DIB icon image (BITMAPINFOHEADER + bottom-up BGRA + 1-bpp AND mask).
fn build_icon_dib(size: u32) -> Vec<u8> {
    let rgba = brand_icon::generate_brand_icon_rgba(size);
    let s = size as usize;
    let and_row_bytes = (s.div_ceil(32)) * 4;
    let xor_bytes = s * s * 4;
    let and_bytes = and_row_bytes * s;

    let mut dib = Vec::with_capacity(40 + xor_bytes + and_bytes);
    // BITMAPINFOHEADER (40 bytes)
    push_u32(&mut dib, 40);
    push_u32(&mut dib, size);
    push_u32(&mut dib, size * 2); // XOR + AND combined height
    push_u16(&mut dib, 1);        // biPlanes
    push_u16(&mut dib, 32);       // biBitCount
    push_u32(&mut dib, 0);        // BI_RGB
    push_u32(&mut dib, (xor_bytes + and_bytes) as u32);
    push_u32(&mut dib, 0);
    push_u32(&mut dib, 0);
    push_u32(&mut dib, 0);
    push_u32(&mut dib, 0);

    // XOR bitmap: bottom-up BGRA
    for y in (0..s).rev() {
        for x in 0..s {
            let i = (y * s + x) * 4;
            dib.push(rgba[i + 2]); // B
            dib.push(rgba[i + 1]); // G
            dib.push(rgba[i]);     // R
            dib.push(rgba[i + 3]); // A
        }
    }

    // 1-bpp AND mask: bottom-up, 1 = transparent, 0 = opaque
    for y in (0..s).rev() {
        let mut row = vec![0u8; and_row_bytes];
        for x in 0..s {
            let a = rgba[(y * s + x) * 4 + 3];
            if a == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        dib.extend_from_slice(&row);
    }

    dib
}

/// Appends one numeric-type, numeric-name resource entry to a 32-bit Win32 `.res` stream.
fn append_res_entry(res: &mut Vec<u8>, res_type: u16, res_id: u16, data: &[u8]) {
    push_u32(res, data.len() as u32);
    push_u32(res, 32); // HeaderSize for numeric TYPE + numeric NAME
    push_u16(res, 0xFFFF);
    push_u16(res, res_type);
    push_u16(res, 0xFFFF);
    push_u16(res, res_id);
    push_u32(res, 0);      // DataVersion
    push_u16(res, 0x1030); // MOVEABLE | PURE | DISCARDABLE
    push_u16(res, 0x0409); // en-US
    push_u32(res, 0);      // Version
    push_u32(res, 0);      // Characteristics
    res.extend_from_slice(data);
    pad4(res);
}

fn main() {
    println!("cargo:rerun-if-changed=src/brand_icon.rs");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let sizes: [u32; 4] = [16, 32, 48, 64];
    let mut res = Vec::with_capacity(64 * 1024);

    // 32-byte empty header required at the start of every 32-bit Win32 .res file
    push_u32(&mut res, 0);
    push_u32(&mut res, 32);
    push_u16(&mut res, 0xFFFF);
    push_u16(&mut res, 0);
    push_u16(&mut res, 0xFFFF);
    push_u16(&mut res, 0);
    push_u32(&mut res, 0);
    push_u16(&mut res, 0);
    push_u16(&mut res, 0);
    push_u32(&mut res, 0);
    push_u32(&mut res, 0);

    // Build RT_ICON entries (IDs 1..=4) and matching RT_GROUP_ICON directory (ID 1)
    let mut group = Vec::with_capacity(6 + 14 * sizes.len());
    push_u16(&mut group, 0);                // idReserved
    push_u16(&mut group, 1);                // idType = RES_ICON
    push_u16(&mut group, sizes.len() as u16);

    for (idx, &sz) in sizes.iter().enumerate() {
        let icon_id = (idx + 1) as u16;
        let dib = build_icon_dib(sz);
        append_res_entry(&mut res, 3 /* RT_ICON */, icon_id, &dib);

        let dim_byte = if sz >= 256 { 0u8 } else { sz as u8 };
        group.push(dim_byte); // bWidth
        group.push(dim_byte); // bHeight
        group.push(0);        // bColorCount
        group.push(0);        // bReserved
        push_u16(&mut group, 1);  // wPlanes
        push_u16(&mut group, 32); // wBitCount
        push_u32(&mut group, dib.len() as u32);
        push_u16(&mut group, icon_id);
    }

    append_res_entry(&mut res, 14 /* RT_GROUP_ICON */, 1, &group);

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let res_path = out_dir.join("wallflow_icon.res");
    fs::write(&res_path, &res).expect("Failed to write wallflow_icon.res");

    // Link embedded icon resource directly into the wallflow.exe binary (zero external tools needed!)
    println!("cargo:rustc-link-arg-bin=wallflow={}", res_path.display());
}
