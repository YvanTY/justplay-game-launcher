//! Stand-in for the `dlltool.exe` bundled with Rust's windows-gnu toolchain, which needs an
//! assembler (`as.exe`) the toolchain doesn't ship. Rust only asks dlltool to turn a `.def`
//! file into an import library (`-d <def> -D <dll> -l <lib>`), so this writes that library
//! directly, in the same layout GNU dlltool uses (a head object with the import descriptor,
//! one object per function, a tail with the terminators and the DLL name).
//!
//! Every library gets its own unique symbol and member names: Rust makes one import library
//! per crate, so several libraries for the same DLL (kernel32.dll, say) end up in one link,
//! and each must keep its own descriptor and thunk list for GNU ld to wire them all up.
//!
//! Build: rustc +stable-x86_64-pc-windows-gnu -O main.rs -o dlltool.exe
//! Install: in the toolchain's lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained, with the
//! original renamed dlltool-gnu.exe (build-gnu.ps1 does both).

use std::collections::hash_map::DefaultHasher;
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::process::exit;
use std::time::{SystemTime, UNIX_EPOCH};

// COFF constants (x86-64).
const MACHINE_AMD64: u16 = 0x8664;
const REL_AMD64_ADDR32NB: u16 = 3;
const REL_AMD64_REL32: u16 = 4;
const CLASS_EXTERNAL: u8 = 2;
const CLASS_STATIC: u8 = 3;
const TYPE_FUNCTION: u16 = 0x20;
const SCN_CODE: u32 = 0x0000_0020;
const SCN_DATA: u32 = 0x0000_0040;
const SCN_ALIGN_2: u32 = 0x0020_0000;
const SCN_ALIGN_4: u32 = 0x0030_0000;
const SCN_ALIGN_8: u32 = 0x0040_0000;
const SCN_EXECUTE: u32 = 0x2000_0000;
const SCN_READ: u32 = 0x4000_0000;
const SCN_WRITE: u32 = 0x8000_0000;
const IDATA: u32 = SCN_DATA | SCN_READ | SCN_WRITE;

struct Section {
    name: &'static str,
    data: Vec<u8>,
    /// (offset in data, symbol index, relocation type)
    relocs: Vec<(u32, u32, u16)>,
    flags: u32,
}

struct Symbol {
    name: String,
    value: u32,
    /// 1-based section number; 0 = undefined (external reference).
    section: i16,
    kind: u16,
    class: u8,
}

/// A COFF object: sections, then their section symbols (indices 0..n), then `extra` symbols.
struct Object {
    sections: Vec<Section>,
    extra: Vec<Symbol>,
}

impl Object {
    /// Index of the symbol for section `i` (0-based) in the symbol table.
    fn section_symbol(i: usize) -> u32 {
        i as u32
    }

    /// Index of the `j`-th extra symbol.
    fn extra_symbol(&self, j: usize) -> u32 {
        (self.sections.len() + j) as u32
    }

    fn write(&self) -> Vec<u8> {
        let mut symbols: Vec<Symbol> = self
            .sections
            .iter()
            .enumerate()
            .map(|(i, s)| Symbol {
                name: s.name.to_string(),
                value: 0,
                section: (i + 1) as i16,
                kind: 0,
                class: CLASS_STATIC,
            })
            .collect();
        symbols.extend(self.extra.iter().map(|s| Symbol {
            name: s.name.clone(),
            value: s.value,
            section: s.section,
            kind: s.kind,
            class: s.class,
        }));

        let header_size = 20 + 40 * self.sections.len();
        let mut body = Vec::new();
        let mut headers = Vec::new();
        for s in &self.sections {
            let data_at = if s.data.is_empty() {
                0
            } else {
                header_size + body.len()
            };
            body.extend_from_slice(&s.data);
            let relocs_at = if s.relocs.is_empty() {
                0
            } else {
                header_size + body.len()
            };
            for &(offset, symbol, kind) in &s.relocs {
                body.extend_from_slice(&offset.to_le_bytes());
                body.extend_from_slice(&symbol.to_le_bytes());
                body.extend_from_slice(&kind.to_le_bytes());
            }
            let mut h = Vec::with_capacity(40);
            let mut name = [0u8; 8];
            name[..s.name.len()].copy_from_slice(s.name.as_bytes());
            h.extend_from_slice(&name);
            h.extend_from_slice(&0u32.to_le_bytes()); // VirtualSize
            h.extend_from_slice(&0u32.to_le_bytes()); // VirtualAddress
            h.extend_from_slice(&(s.data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data_at as u32).to_le_bytes());
            h.extend_from_slice(&(relocs_at as u32).to_le_bytes());
            h.extend_from_slice(&0u32.to_le_bytes()); // PointerToLinenumbers
            h.extend_from_slice(&(s.relocs.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes()); // NumberOfLinenumbers
            h.extend_from_slice(&s.flags.to_le_bytes());
            headers.push(h);
        }
        let symtab_at = header_size + body.len();

        let mut strings = Vec::new();
        let mut symtab = Vec::new();
        for s in &symbols {
            if s.name.len() <= 8 {
                let mut name = [0u8; 8];
                name[..s.name.len()].copy_from_slice(s.name.as_bytes());
                symtab.extend_from_slice(&name);
            } else {
                symtab.extend_from_slice(&0u32.to_le_bytes());
                symtab.extend_from_slice(&((4 + strings.len()) as u32).to_le_bytes());
                strings.extend_from_slice(s.name.as_bytes());
                strings.push(0);
            }
            symtab.extend_from_slice(&s.value.to_le_bytes());
            symtab.extend_from_slice(&s.section.to_le_bytes());
            symtab.extend_from_slice(&s.kind.to_le_bytes());
            symtab.push(s.class);
            symtab.push(0); // no aux records
        }

        let mut out = Vec::new();
        out.extend_from_slice(&MACHINE_AMD64.to_le_bytes());
        out.extend_from_slice(&(self.sections.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
        out.extend_from_slice(&(symtab_at as u32).to_le_bytes());
        out.extend_from_slice(&(symbols.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // SizeOfOptionalHeader
        out.extend_from_slice(&0u16.to_le_bytes()); // Characteristics
        for h in headers {
            out.extend_from_slice(&h);
        }
        out.extend_from_slice(&body);
        out.extend_from_slice(&symtab);
        out.extend_from_slice(&((4 + strings.len()) as u32).to_le_bytes());
        out.extend_from_slice(&strings);
        out
    }
}

fn extern_def(name: &str, section: i16, kind: u16) -> Symbol {
    Symbol {
        name: name.to_string(),
        value: 0,
        section,
        kind,
        class: CLASS_EXTERNAL,
    }
}

fn extern_ref(name: &str) -> Symbol {
    extern_def(name, 0, 0)
}

fn pad_even(mut v: Vec<u8>) -> Vec<u8> {
    if v.len() % 2 == 1 {
        v.push(0);
    }
    v
}

/// The import descriptor: OriginalFirstThunk, Name and FirstThunk point at this library's
/// own lists, which the members fill and the tail terminates.
fn head(tag: &str) -> Object {
    let mut o = Object {
        sections: vec![
            Section {
                name: ".idata$2",
                data: vec![0; 20],
                relocs: vec![],
                flags: IDATA | SCN_ALIGN_4,
            },
            Section {
                name: ".idata$5",
                data: vec![],
                relocs: vec![],
                flags: IDATA | SCN_ALIGN_8,
            },
            Section {
                name: ".idata$4",
                data: vec![],
                relocs: vec![],
                flags: IDATA | SCN_ALIGN_8,
            },
        ],
        extra: vec![
            extern_def(&format!("_head_{tag}"), 1, 0),
            extern_ref(&format!("{tag}_iname")),
        ],
    };
    let iname = o.extra_symbol(1);
    o.sections[0].relocs = vec![
        (0, Object::section_symbol(2), REL_AMD64_ADDR32NB), // OriginalFirstThunk -> .idata$4
        (12, iname, REL_AMD64_ADDR32NB),                    // Name
        (16, Object::section_symbol(1), REL_AMD64_ADDR32NB), // FirstThunk -> .idata$5
    ];
    o
}

struct Export {
    symbol: String,
    import_name: String,
    ordinal: Option<u16>,
    no_name: bool,
    data: bool,
}

/// One imported function (or variable): its IAT and lookup entries, its hint/name, and for
/// functions a `jmp *__imp_name` thunk.
fn member(tag: &str, e: &Export) -> Object {
    let by_ordinal = e.no_name && e.ordinal.is_some();
    let entry = if by_ordinal {
        (0x8000_0000_0000_0000u64 | e.ordinal.unwrap() as u64)
            .to_le_bytes()
            .to_vec()
    } else {
        vec![0; 8]
    };
    let mut sections = vec![
        Section {
            name: ".idata$7",
            data: vec![0; 4],
            relocs: vec![],
            flags: IDATA | SCN_ALIGN_4,
        },
        Section {
            name: ".idata$5",
            data: entry.clone(),
            relocs: vec![],
            flags: IDATA | SCN_ALIGN_8,
        },
        Section {
            name: ".idata$4",
            data: entry,
            relocs: vec![],
            flags: IDATA | SCN_ALIGN_8,
        },
    ];
    let hint_name_section = if by_ordinal {
        None
    } else {
        let mut hint_name = e.ordinal.unwrap_or(0).to_le_bytes().to_vec();
        hint_name.extend_from_slice(e.import_name.as_bytes());
        hint_name.push(0);
        sections.push(Section {
            name: ".idata$6",
            data: pad_even(hint_name),
            relocs: vec![],
            flags: IDATA | SCN_ALIGN_2,
        });
        Some(sections.len() - 1)
    };
    let text_section = if e.data {
        None
    } else {
        sections.push(Section {
            name: ".text",
            data: vec![0xFF, 0x25, 0, 0, 0, 0, 0x90, 0x90], // jmp *__imp_name(%rip)
            relocs: vec![],
            flags: SCN_CODE | SCN_EXECUTE | SCN_READ | SCN_ALIGN_4,
        });
        Some(sections.len() - 1)
    };
    let mut o = Object {
        sections,
        extra: vec![
            extern_def(&format!("__imp_{}", e.symbol), 2, 0),
            extern_ref(&format!("_head_{tag}")),
        ],
    };
    if let Some(t) = text_section {
        o.extra
            .push(extern_def(&e.symbol, (t + 1) as i16, TYPE_FUNCTION));
    }
    let imp = o.extra_symbol(0);
    let head = o.extra_symbol(1);
    // Pulls this library's head (and so its descriptor) into the link.
    o.sections[0].relocs = vec![(0, head, REL_AMD64_ADDR32NB)];
    if let Some(hn) = hint_name_section {
        let hn = Object::section_symbol(hn);
        o.sections[1].relocs = vec![(0, hn, REL_AMD64_ADDR32NB)];
        o.sections[2].relocs = vec![(0, hn, REL_AMD64_ADDR32NB)];
    }
    if let Some(t) = text_section {
        o.sections[t].relocs = vec![(2, imp, REL_AMD64_REL32)];
    }
    o
}

/// The zero entries that end both thunk lists, and the DLL's name.
fn tail(tag: &str, dll: &str) -> Object {
    let mut name = dll.as_bytes().to_vec();
    name.push(0);
    Object {
        sections: vec![
            Section {
                name: ".idata$4",
                data: vec![0; 8],
                relocs: vec![],
                flags: IDATA | SCN_ALIGN_8,
            },
            Section {
                name: ".idata$5",
                data: vec![0; 8],
                relocs: vec![],
                flags: IDATA | SCN_ALIGN_8,
            },
            Section {
                name: ".idata$7",
                data: pad_even(name),
                relocs: vec![],
                flags: IDATA | SCN_ALIGN_2,
            },
        ],
        extra: vec![extern_def(&format!("{tag}_iname"), 3, 0)],
    }
}

/// A GNU `ar` archive with a symbol index ("/") and a long-name table ("//").
fn archive(members: &[(String, Vec<u8>, Vec<String>)]) -> Vec<u8> {
    fn header(name: &str, size: usize) -> Vec<u8> {
        let h = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            name, "0", "0", "0", "644", size
        );
        assert_eq!(h.len(), 60);
        h.into_bytes()
    }
    let padded = |n: usize| n + n % 2;

    let mut long_names = Vec::new();
    let mut name_fields = Vec::new();
    for (name, _, _) in members {
        name_fields.push(format!("/{}", long_names.len()));
        long_names.extend_from_slice(name.as_bytes());
        long_names.extend_from_slice(b"/\n");
    }
    let symbol_count: usize = members.iter().map(|m| m.2.len()).sum();
    let symtab_size = 4
        + 4 * symbol_count
        + members
            .iter()
            .flat_map(|m| &m.2)
            .map(|s| s.len() + 1)
            .sum::<usize>();

    let mut offset = 8 + 60 + padded(symtab_size) + 60 + padded(long_names.len());
    let mut offsets = Vec::new();
    for (_, data, _) in members {
        offsets.push(offset);
        offset += 60 + padded(data.len());
    }

    let mut out = b"!<arch>\n".to_vec();
    out.extend(header("/", symtab_size));
    out.extend_from_slice(&(symbol_count as u32).to_be_bytes());
    for (i, m) in members.iter().enumerate() {
        for _ in &m.2 {
            out.extend_from_slice(&(offsets[i] as u32).to_be_bytes());
        }
    }
    for s in members.iter().flat_map(|m| &m.2) {
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }
    if symtab_size % 2 == 1 {
        out.push(b'\n');
    }
    out.extend(header("//", long_names.len()));
    out.extend_from_slice(&long_names);
    if long_names.len() % 2 == 1 {
        out.push(b'\n');
    }
    for (i, (_, data, _)) in members.iter().enumerate() {
        out.extend(header(&name_fields[i], data.len()));
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

/// The EXPORTS of a .def file: `name[=internal | == import] [@ordinal [NONAME]] [DATA]`.
fn parse_def(text: &str) -> Vec<Export> {
    let mut exports = Vec::new();
    let mut in_exports = false;
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        if upper == "EXPORTS" {
            in_exports = true;
            continue;
        }
        if upper.starts_with("LIBRARY") || upper.starts_with("NAME") {
            in_exports = false;
            continue;
        }
        if !in_exports {
            continue;
        }
        let unquote = |s: &str| s.trim_matches('"').to_string();
        let (head, rest) = match line.find(char::is_whitespace) {
            Some(i) => (&line[..i], line[i..].trim()),
            None => (line, ""),
        };
        let mut tokens: Vec<&str> = rest.split_whitespace().collect();
        let (symbol, mut import_name) = if let Some((a, b)) = head.split_once("==") {
            (unquote(a), unquote(b))
        } else if let Some((a, _)) = head.split_once('=') {
            (unquote(a), unquote(a))
        } else {
            (unquote(head), unquote(head))
        };
        // "name == import" written with spaces.
        if tokens.first() == Some(&"==") && tokens.len() >= 2 {
            import_name = unquote(tokens[1]);
            tokens.drain(..2);
        }
        let mut e = Export {
            symbol,
            import_name,
            ordinal: None,
            no_name: false,
            data: false,
        };
        for t in tokens {
            match t.to_ascii_uppercase().as_str() {
                "NONAME" => e.no_name = true,
                "DATA" | "CONSTANT" => e.data = true,
                "PRIVATE" => {}
                other => {
                    if let Some(n) = other.strip_prefix('@').and_then(|n| n.parse().ok()) {
                        e.ordinal = Some(n);
                    }
                }
            }
        }
        exports.push(e);
    }
    exports
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let (Some(def), Some(dll), Some(out)) = (value("-d"), value("-D"), value("-l")) else {
        eprintln!("dlltool shim: expected -d <def> -D <dll> -l <lib>, got {args:?}");
        exit(2);
    };
    let text = fs::read_to_string(&def).unwrap_or_else(|e| {
        eprintln!("dlltool shim: cannot read {def}: {e}");
        exit(1);
    });
    let exports = parse_def(&text);

    // Unique per library, so libraries for the same DLL from different crates don't collide.
    let mut hasher = DefaultHasher::new();
    out.hash(&mut hasher);
    dll.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        .hash(&mut hasher);
    let tag = format!("rsimp{:016x}", hasher.finish());

    let mut members = vec![(
        format!("{tag}_h.o"),
        head(&tag).write(),
        vec![format!("_head_{tag}")],
    )];
    for (i, e) in exports.iter().enumerate() {
        let mut symbols = vec![format!("__imp_{}", e.symbol)];
        if !e.data {
            symbols.push(e.symbol.clone());
        }
        members.push((format!("{tag}_s{i:05}.o"), member(&tag, e).write(), symbols));
    }
    members.push((
        format!("{tag}_t.o"),
        tail(&tag, &dll).write(),
        vec![format!("{tag}_iname")],
    ));

    if let Err(e) = fs::write(&out, archive(&members)) {
        eprintln!("dlltool shim: cannot write {out}: {e}");
        exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_def_lines() {
        let e = parse_def(
            "LIBRARY kernel32.dll\nEXPORTS\n    CloseHandle\n  Foo @12 NONAME\n  gVar DATA\n  a == b\n",
        );
        assert_eq!(e.len(), 4);
        assert_eq!(e[0].symbol, "CloseHandle");
        assert_eq!((e[1].ordinal, e[1].no_name), (Some(12), true));
        assert!(e[2].data);
        assert_eq!((e[3].symbol.as_str(), e[3].import_name.as_str()), ("a", "b"));
    }
}
