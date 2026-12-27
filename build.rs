use std::env;
use std::fs;
use std::path::PathBuf;

const ICO_PATH: &str = "assets/frostbar.ico";

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const LANG_EN_US: u32 = 0x0409;
const DIR_FLAG: u32 = 0x8000_0000;

struct IcoEntry<'a> {
    width: u8,
    height: u8,
    color_count: u8,
    reserved: u8,
    planes: u16,
    bit_count: u16,
    data: &'a [u8],
}

fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn parse_ico(ico: &[u8]) -> Vec<IcoEntry<'_>> {
    assert!(ico.len() >= 6, "{ICO_PATH}: truncated ICONDIR header");
    let reserved = read_u16_le(ico, 0);
    let kind = read_u16_le(ico, 2);
    let count = read_u16_le(ico, 4) as usize;
    assert!(
        reserved == 0 && kind == 1 && count > 0,
        "{ICO_PATH}: invalid ICO header"
    );
    assert!(
        ico.len() >= 6 + count * 16,
        "{ICO_PATH}: truncated ICONDIRENTRY table"
    );

    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let base = 6 + i * 16;
        let bytes_in_res = read_u32_le(ico, base + 8) as usize;
        let image_offset = read_u32_le(ico, base + 12) as usize;
        let end = image_offset
            .checked_add(bytes_in_res)
            .expect("ICO entry offset overflow");
        assert!(end <= ico.len(), "{ICO_PATH}: entry {i} out of bounds");
        entries.push(IcoEntry {
            width: ico[base],
            height: ico[base + 1],
            color_count: ico[base + 2],
            reserved: ico[base + 3],
            planes: read_u16_le(ico, base + 4),
            bit_count: read_u16_le(ico, base + 6),
            data: &ico[image_offset..end],
        });
    }
    entries
}

fn build_group_icon_blob(entries: &[IcoEntry<'_>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(6 + entries.len() * 14);
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (idx, e) in entries.iter().enumerate() {
        out.push(e.width);
        out.push(e.height);
        out.push(e.color_count);
        out.push(e.reserved);
        out.extend_from_slice(&e.planes.to_le_bytes());
        out.extend_from_slice(&e.bit_count.to_le_bytes());
        out.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&((idx + 1) as u16).to_le_bytes());
    }
    out
}

fn push_res_dir_header(buf: &mut Vec<u8>, id_entries: u16) {
    buf.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    buf.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    buf.extend_from_slice(&0u16.to_le_bytes()); // MajorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // MinorVersion
    buf.extend_from_slice(&0u16.to_le_bytes()); // NumberOfNamedEntries
    buf.extend_from_slice(&id_entries.to_le_bytes());
}

fn push_res_dir_entry(buf: &mut Vec<u8>, id: u32, offset: u32) {
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&offset.to_le_bytes());
}

/// Builds a standalone COFF `.obj` containing a `.rsrc` section with RT_ICON + RT_GROUP_ICON #1.
/// Works identically with GNU ld/lld and MSVC link.exe without requiring windres.exe or rc.exe.
fn build_icon_coff(ico: &[u8], machine: u16, reloc_type: u16) -> Vec<u8> {
    let entries = parse_ico(ico);
    let group_blob = build_group_icon_blob(&entries);
    let n = entries.len();
    let total_blobs = n + 1;

    let mut blobs: Vec<&[u8]> = Vec::with_capacity(total_blobs);
    for e in &entries {
        blobs.push(e.data);
    }
    blobs.push(&group_blob);

    // Fixed offsets inside `.rsrc`
    let off_icon_dir: u32 = 16 + 2 * 8; // 32
    let off_group_dir: u32 = off_icon_dir + 16 + (n as u32) * 8;
    let off_lang_base: u32 = off_group_dir + 16 + 8;
    let off_data_entry_base: u32 = off_lang_base + (total_blobs as u32) * 24;
    let off_blobs_base: u32 = off_data_entry_base + (total_blobs as u32) * 16;

    let mut blob_offsets = Vec::with_capacity(total_blobs);
    let mut cur = off_blobs_base;
    for b in &blobs {
        blob_offsets.push(cur);
        cur += (b.len() as u32).next_multiple_of(4);
    }

    let mut rsrc = Vec::with_capacity(cur as usize);

    // Level 1: Root (types sorted ascending: RT_ICON=3, RT_GROUP_ICON=14)
    push_res_dir_header(&mut rsrc, 2);
    push_res_dir_entry(&mut rsrc, RT_ICON, DIR_FLAG | off_icon_dir);
    push_res_dir_entry(&mut rsrc, RT_GROUP_ICON, DIR_FLAG | off_group_dir);

    // Level 2a: RT_ICON IDs 1..=n
    push_res_dir_header(&mut rsrc, n as u16);
    for i in 0..n {
        let lang_off = off_lang_base + (i as u32) * 24;
        push_res_dir_entry(&mut rsrc, (i + 1) as u32, DIR_FLAG | lang_off);
    }

    // Level 2b: RT_GROUP_ICON ID 1
    push_res_dir_header(&mut rsrc, 1);
    let group_lang_off = off_lang_base + (n as u32) * 24;
    push_res_dir_entry(&mut rsrc, 1, DIR_FLAG | group_lang_off);

    // Level 3: Language directories (1 entry each -> IMAGE_RESOURCE_DATA_ENTRY)
    for k in 0..total_blobs {
        let data_entry_off = off_data_entry_base + (k as u32) * 16;
        push_res_dir_header(&mut rsrc, 1);
        push_res_dir_entry(&mut rsrc, LANG_EN_US, data_entry_off);
    }

    // Data entries + ADDR32NB relocation offsets
    let mut reloc_vaddrs = Vec::with_capacity(total_blobs);
    for k in 0..total_blobs {
        reloc_vaddrs.push(rsrc.len() as u32);
        rsrc.extend_from_slice(&blob_offsets[k].to_le_bytes()); // relocated relative to .rsrc
        rsrc.extend_from_slice(&(blobs[k].len() as u32).to_le_bytes());
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // CodePage
        rsrc.extend_from_slice(&0u32.to_le_bytes()); // Reserved
    }

    // Resource data payloads (4-byte aligned)
    for b in &blobs {
        rsrc.extend_from_slice(b);
        while !rsrc.len().is_multiple_of(4) {
            rsrc.push(0);
        }
    }

    // Assemble COFF object: FileHeader(20) + SectionHeader(40) + .rsrc + Relocs + SymTab(18) + StrTab(4)
    let rsrc_size = rsrc.len() as u32;
    let num_relocs = reloc_vaddrs.len() as u16;
    let ptr_raw_data: u32 = 20 + 40;
    let ptr_relocs: u32 = ptr_raw_data + rsrc_size;
    let ptr_symtab: u32 = ptr_relocs + (num_relocs as u32) * 10;

    let mut obj = Vec::with_capacity((ptr_symtab + 18 + 4) as usize);

    // IMAGE_FILE_HEADER
    obj.extend_from_slice(&machine.to_le_bytes());
    obj.extend_from_slice(&1u16.to_le_bytes()); // NumberOfSections
    obj.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
    obj.extend_from_slice(&ptr_symtab.to_le_bytes());
    obj.extend_from_slice(&1u32.to_le_bytes()); // NumberOfSymbols
    obj.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
    obj.extend_from_slice(&0u16.to_le_bytes()); // Characteristics

    // IMAGE_SECTION_HEADER (.rsrc)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
    obj.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
    obj.extend_from_slice(&rsrc_size.to_le_bytes());
    obj.extend_from_slice(&ptr_raw_data.to_le_bytes());
    obj.extend_from_slice(&ptr_relocs.to_le_bytes());
    obj.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
    obj.extend_from_slice(&num_relocs.to_le_bytes());
    obj.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
                                                // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_ALIGN_4BYTES | IMAGE_SCN_MEM_READ
    obj.extend_from_slice(&0x4030_0040u32.to_le_bytes());

    // Section raw data
    obj.extend_from_slice(&rsrc);

    // Relocations pointing to symbol 0 (`.rsrc`)
    for va in reloc_vaddrs {
        obj.extend_from_slice(&va.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes()); // SymbolTableIndex = 0
        obj.extend_from_slice(&reloc_type.to_le_bytes());
    }

    // Symbol 0: static section symbol `.rsrc` (SectionNumber = 1, StorageClass = STATIC)
    obj.extend_from_slice(b".rsrc\0\0\0");
    obj.extend_from_slice(&0u32.to_le_bytes()); // Value
    obj.extend_from_slice(&1i16.to_le_bytes()); // SectionNumber (1-based)
    obj.extend_from_slice(&0u16.to_le_bytes()); // Type
    obj.push(3); // IMAGE_SYM_CLASS_STATIC
    obj.push(0); // NumberOfAuxSymbols

    // Empty COFF string table
    obj.extend_from_slice(&4u32.to_le_bytes());

    obj
}

fn main() {
    println!("cargo:rerun-if-changed={ICO_PATH}");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let (machine, reloc_type) = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => (0x8664u16, 0x0003u16),  // AMD64, ADDR32NB
        Ok("aarch64") => (0xAA64u16, 0x0002u16), // ARM64, ADDR32NB
        Ok("x86") => (0x014Cu16, 0x0007u16),     // I386, DIR32NB
        other => panic!("unsupported Windows target arch for icon COFF: {other:?}"),
    };

    let ico = fs::read(ICO_PATH).unwrap_or_else(|e| panic!("failed to read {ICO_PATH}: {e}"));
    let obj = build_icon_coff(&ico, machine, reloc_type);

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let obj_path = out_dir.join("frostbar_icon.obj");
    fs::write(&obj_path, obj).expect("failed to write frostbar_icon.obj");

    println!("cargo:rustc-link-arg-bin=frostbar={}", obj_path.display());
}
