//! Games installed by Steam. Many of them (Rogue Company, anything using Steam sign-in or
//! Steamworks) refuse to run, or can't log in, when their exe is started directly: Steam has to
//! start them so they get the signed-in account. An exe inside a Steam library is recognised by
//! its folder and the library's app manifest, with no Steam API or account needed.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamApp {
    pub id: u32,
    /// The game's install folder (`<library>\steamapps\common\<installdir>`).
    pub dir: PathBuf,
}

/// The Steam app `exe` belongs to: it sits under `<library>\steamapps\common\<installdir>` and
/// `<library>\steamapps\appmanifest_<id>.acf` names that installdir.
pub fn for_exe(exe: &Path) -> Option<SteamApp> {
    let is = |dir: Option<&Path>, name: &str| {
        dir.and_then(Path::file_name)
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
    };
    let install = exe.ancestors().skip(1).find(|dir| {
        let common = dir.parent();
        is(common, "common") && is(common.and_then(Path::parent), "steamapps")
    })?;
    let installdir = install.file_name()?.to_string_lossy().to_string();
    let steamapps = install.parent()?.parent()?;
    for entry in std::fs::read_dir(steamapps).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else {
            continue;
        };
        let matches = acf_value(&text, "installdir")
            .is_some_and(|dir| dir.eq_ignore_ascii_case(&installdir));
        if let (true, Some(id)) = (matches, acf_value(&text, "appid").and_then(|id| id.parse().ok()))
        {
            return Some(SteamApp {
                id,
                dir: install.to_path_buf(),
            });
        }
    }
    None
}

/// The URL that asks Steam to start the app, passing `args` on to the game.
pub fn launch_url(id: u32, args: &[String]) -> String {
    if args.is_empty() {
        return format!("steam://rungameid/{id}");
    }
    let joined = args
        .iter()
        .map(|arg| {
            if arg.contains(' ') {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let encoded: String = joined
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("steam://run/{id}//{encoded}/")
}

/// One top-level `"key" "value"` from a Steam .acf (KeyValues) file.
fn acf_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let parts: Vec<&str> = line.split('"').collect();
        (parts.len() >= 4 && parts[1].eq_ignore_ascii_case(key)).then(|| parts[3].to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "\"AppState\"\n{\n\t\"appid\"\t\t\"872200\"\n\t\"name\"\t\t\"Rogue Company\"\n\t\"installdir\"\t\t\"Rogue Company\"\n}\n";

    fn library(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("justplay-steam-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("steamapps").join("common").join("Rogue Company");
        std::fs::create_dir_all(game.join("RogueCompany").join("Binaries")).unwrap();
        std::fs::write(root.join("steamapps").join("appmanifest_872200.acf"), MANIFEST).unwrap();
        root
    }

    #[test]
    fn an_exe_in_a_steam_library_is_its_app() {
        let root = library("found");
        let exe = root.join(r"SteamApps\Common\Rogue Company\RogueCompany\Binaries\RogueCompany.exe");
        let app = for_exe(&exe).expect("found by its manifest");
        assert_eq!(app.id, 872200);
        assert!(app.dir.ends_with("Rogue Company"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn other_exes_are_not_steam_apps() {
        let root = library("other");
        assert_eq!(for_exe(&root.join(r"steamapps\common\Other Game\game.exe")), None);
        assert_eq!(for_exe(Path::new(r"E:\Games\God of War\GoW.exe")), None);
        let _ = std::fs::remove_dir_all(root);
    }

    /// Checks a real installed game:
    /// `$env:STEAM_EXE = "G:\...\game.exe"; cargo test real_steam_game -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_steam_game() {
        let exe = PathBuf::from(std::env::var("STEAM_EXE").unwrap());
        let app = for_exe(&exe).expect("a Steam game");
        println!("{} -> app {} in {}", exe.display(), app.id, app.dir.display());
        println!("launch: {}", launch_url(app.id, &[]));
    }

    #[test]
    fn launch_urls_carry_arguments() {
        assert_eq!(launch_url(872200, &[]), "steam://rungameid/872200");
        assert_eq!(
            launch_url(10, &["-windowed".into(), "a b".into()]),
            "steam://run/10//-windowed%20%22a%20b%22/"
        );
    }
}
