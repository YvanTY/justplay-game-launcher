//! The launcher's language. English is written in the code; every other language is a file in
//! `lang/` (`lang/es.toml`), built into the exe by build.rs, that maps each English text to its
//! translation. A text a language lacks shows in English.
//!
//! In Rust, `"Play"` is the text in the current language and `tr!("Renamed to {name}",
//! name = title)` fills in its `{placeholders}`, which a translation may reorder. In Slint it is
//! `Tr.t("Play")`. Adding a language is described in README.md.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::Deserialize;

/// Made by build.rs: `&[("es", include_s".../lang/es.toml"), ...]`, sorted by code.
static FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/languages.rs"));

/// The language in use, as an index into `languages()`.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// A text in the current language (see the module's notes).
macro_rules! tr {
    ($text:literal) => {
        $crate::i18n::text($text)
    };
    ($text:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::text($text),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
}

/// A file in `lang/`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    /// The language's own name for itself, shown in Settings.
    name: String,
    strings: HashMap<String, String>,
}

pub struct Language {
    /// The file's name without its extension ("es"), saved in state.json.
    pub code: &'static str,
    pub name: String,
    strings: HashMap<String, String>,
}

/// English first, then the files in `lang/`.
fn languages() -> &'static [Language] {
    static LANGUAGES: OnceLock<Vec<Language>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut all = vec![Language {
            code: "en",
            name: "English".into(),
            strings: HashMap::new(),
        }];
        for &(code, file) in FILES {
            match toml::from_str::<Catalog>(file) {
                Ok(Catalog { name, strings }) => all.push(Language {
                    code,
                    name,
                    strings,
                }),
                Err(e) => crate::diag::log(&format!("language {code} left out: {e}")),
            }
        }
        all
    })
}

pub fn current() -> &'static Language {
    &languages()[CURRENT.load(Ordering::Relaxed)]
}

/// Uses the language with this code; English when there is none (a first start, or a language
/// this version lacks).
pub fn set(code: &str) {
    let index = languages().iter().position(|l| l.code == code).unwrap_or(0);
    CURRENT.store(index, Ordering::Relaxed);
}

/// The code of the language `delta` places after the current one, wrapping around.
pub fn step(delta: i32) -> &'static str {
    let index = CURRENT.load(Ordering::Relaxed) as i32 + delta;
    languages()[index.rem_euclid(languages().len() as i32) as usize].code
}

pub fn text(english: &'static str) -> &'static str {
    lookup(english).unwrap_or(english)
}

/// The translation of a text that isn't built in (the ones Slint asks for).
pub fn lookup(english: &str) -> Option<&'static str> {
    current().strings.get(english).map(String::as_str)
}

/// Replaces each `{name}` in `template` by its value. Values are never searched themselves: a
/// game's title may hold braces.
pub fn fill(template: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let value = rest.find('}').and_then(|end| {
            let (_, value) = values.iter().find(|(name, _)| *name == &rest[1..end])?;
            Some((value, end))
        });
        match value {
            Some((value, end)) => {
                out.push_str(&value.to_string());
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    /// The string literals that follow `marker` in a source file, unescaped.
    fn literals(source: &str, marker: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (at, _) in source.match_indices(marker) {
            let after = source[at + marker.len()..].trim_start();
            let Some(body) = after.strip_prefix('"') else {
                continue;
            };
            let mut text = String::new();
            let mut chars = body.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' => match chars.next().expect("an escape") {
                        'n' => text.push('\n'),
                        'u' => {
                            let hex: String =
                                chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                            let code = u32::from_str_radix(&hex, 16).expect("a \\u{..} escape");
                            text.push(char::from_u32(code).expect("a character"));
                        }
                        // A line continuation: the next line's indent isn't part of the text.
                        c if c.is_whitespace() => {
                            while chars.next_if(|c| c.is_whitespace()).is_some() {}
                        }
                        other => text.push(other),
                    },
                    c => text.push(c),
                }
            }
            found.push(text);
        }
        found
    }

    fn collect(dir: &Path, extension: &str, marker: &str, into: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, extension, marker, into);
            } else if path.extension().is_some_and(|e| e == extension) && !path.ends_with("i18n.rs")
            {
                into.extend(literals(&std::fs::read_to_string(&path).unwrap(), marker));
            }
        }
    }

    /// Every text the launcher can show.
    fn used() -> BTreeSet<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut used = BTreeSet::new();
        collect(&root.join("src"), "rs", "tr!(", &mut used);
        collect(&root.join("ui"), "slint", "Tr.t(", &mut used);
        used
    }

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}').map(|(name, _)| name))
            .collect()
    }

    #[test]
    fn every_language_translates_every_text() {
        let used = used();
        assert!(used.len() > 200, "only {} texts found", used.len());
        assert!(!FILES.is_empty());
        for (code, file) in FILES {
            let catalog: Catalog = toml::from_str(file)
                .unwrap_or_else(|e| panic!("lang/{code}.toml can't be read: {e}"));
            let missing: Vec<_> = used
                .iter()
                .filter(|t| !catalog.strings.contains_key(*t))
                .collect();
            assert!(missing.is_empty(), "lang/{code}.toml lacks {missing:#?}");
            let unused: Vec<_> = catalog
                .strings
                .keys()
                .filter(|t| !used.contains(*t))
                .collect();
            assert!(unused.is_empty(), "lang/{code}.toml has unused {unused:#?}");
            for (english, translated) in &catalog.strings {
                assert!(
                    !translated.trim().is_empty(),
                    "{code}: {english:?} is empty"
                );
                assert_eq!(
                    placeholders(english),
                    placeholders(translated),
                    "{code}: placeholders of {english:?}"
                );
            }
        }
    }

    // The tests run side by side and expect English, so none of them changes the language.
    #[test]
    fn english_is_first_and_steps_wrap() {
        assert_eq!(current().code, "en");
        assert_eq!(tr!("Play"), "Play");
        assert_eq!(lookup("Play"), None);
        assert_eq!(step(0), "en");
        assert_eq!(step(-1), languages().last().unwrap().code);
        assert_eq!(step(languages().len() as i32), "en");
        assert!(languages().iter().any(|l| l.code == "es"));
    }

    #[test]
    fn placeholders_are_filled_once() {
        let values: &[(&str, &dyn Display)] = &[("a", &"{b}"), ("b", &2)];
        assert_eq!(fill("{b} then {a}", values), "2 then {b}");
        assert_eq!(fill("{other} {a", values), "{other} {a");
        assert_eq!(fill("plain", &[]), "plain");
    }
}
