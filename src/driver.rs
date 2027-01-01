//! Installs the drivers the launcher's controller features need, from inside the launcher, so
//! the portable download needs nothing else: ViGEmBus (the virtual Xbox controller) and HidHide
//! (hides the real controller from other apps while it is emulated). The official signed
//! installers are built into the exe when packaging\redist holds them (build.rs); otherwise
//! they are downloaded from their GitHub releases. Either way an installer's SHA-256 must match
//! the release's before it runs, elevated (Windows asks for permission once).

use std::borrow::Cow;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    ViGEmBus,
    HidHide,
}

impl Driver {
    pub fn installer_name(self) -> &'static str {
        match self {
            Driver::ViGEmBus => "ViGEmBus_1.22.0_x64_x86_arm64.exe",
            Driver::HidHide => "HidHide_1.5.230_x64.exe",
        }
    }

    #[allow(dead_code)]
    fn url(self) -> &'static str {
        match self {
            Driver::ViGEmBus => {
                "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe"
            }
            Driver::HidHide => {
                "https://github.com/nefarius/HidHide/releases/download/v1.5.230.0/HidHide_1.5.230_x64.exe"
            }
        }
    }

    /// SHA-256 of the installer, signed by Nefarius Software Solutions e.U.
    fn sha256(self) -> &'static str {
        match self {
            Driver::ViGEmBus => "89220a7865076b342892f98865f3499fb7c4cfd673159e89d352c360fd014c6a",
            Driver::HidHide => "f4bbbcb82e6258641b887c74bc81c4c5f66e4aa811808dfc304347687b7605f6",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Driver::ViGEmBus => "ViGEmBus",
            Driver::HidHide => "HidHide",
        }
    }

    fn ready(self) -> bool {
        match self {
            Driver::ViGEmBus => crate::emulation::driver_ready().is_ok(),
            Driver::HidHide => crate::hidhide::installed(),
        }
    }

    fn installer(self) -> Result<Cow<'static, [u8]>, String> {
        let bundled: Option<&'static [u8]> = match self {
            #[cfg(bundled_vigembus)]
            Driver::ViGEmBus => Some(include_bytes!(env!("JUSTPLAY_VIGEMBUS")).as_slice()),
            #[cfg(bundled_hidhide)]
            Driver::HidHide => Some(include_bytes!(env!("JUSTPLAY_HIDHIDE")).as_slice()),
            #[allow(unreachable_patterns)]
            _ => None,
        };
        match bundled {
            Some(bytes) => Ok(Cow::Borrowed(bytes)),
            None => crate::net::get(self.url())
                .map(Cow::Owned)
                .map_err(|e| tr!("could not download {driver}: {e}", driver = self.name(), e = e)),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Installed {
    /// The driver answers: it works now.
    Ready,
    /// The installer finished but the driver only starts after a restart.
    NeedsRestart,
}

/// Runs the installer and waits for it and the driver. Blocks: call it off the UI thread.
pub fn install(driver: Driver) -> Result<Installed, String> {
    let bytes = driver.installer()?;
    if sha256_hex(&bytes) != driver.sha256() {
        return Err(tr!("the {driver} installer is not the expected file", driver = driver.name()));
    }
    let dir = std::env::temp_dir().join("JustPlay");
    std::fs::create_dir_all(&dir).map_err(|e| tr!("could not save the installer: {e}", e = e))?;
    let path = dir.join(driver.installer_name());
    std::fs::write(&path, &bytes).map_err(|e| tr!("could not save the installer: {e}", e = e))?;
    let result = run_elevated(&path, "/passive /norestart");
    let _ = std::fs::remove_file(&path);
    let code = result?;
    crate::diag::log(&format!("{} installer exited with {code}", driver.name()));
    // 3010: installed, Windows wants a restart. 1641: a restart was started.
    let restart = code == 3010 || code == 1641;
    if code != 0 && !restart {
        return Err(tr!(
            "the {driver} installer failed (code {code})",
            driver = driver.name(),
            code = code,
        ));
    }
    // The service may take a moment to start after the installer exits.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if driver.ready() {
            return Ok(Installed::Ready);
        }
        if Instant::now() >= deadline {
            return Ok(Installed::NeedsRestart);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
/// Starts `exe` as administrator (the Windows permission prompt) and returns its exit code.
fn run_elevated(exe: &Path, args: &str) -> Result<u32, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |s: &std::ffi::OsStr| -> Vec<u16> { s.encode_wide().chain([0]).collect() };
    let verb = wide("runas".as_ref());
    let file = wide(exe.as_os_str());
    let params = wide(args.as_ref());
    // SAFETY: every pointer refers to a NUL-terminated buffer that outlives the call, and the
    // process handle returned is closed below.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            let error = GetLastError();
            return Err(if error == ERROR_CANCELLED {
                tr!("Windows' permission prompt was declined").into()
            } else {
                tr!("the driver installer could not start (error {error})", error = error)
            });
        }
        if info.hProcess.is_null() {
            return Err(tr!("the driver installer could not be followed").into());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        let got = GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        if got == 0 {
            return Err(tr!("the driver installer's result is unknown").into());
        }
        Ok(code)
    }
}

/// SHA-256 (FIPS 180-4) as lowercase hex.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (state, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *state = state.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_values() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // Two blocks of padding.
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn the_bundled_installers_are_the_signed_releases() {
        for driver in [Driver::ViGEmBus, Driver::HidHide] {
            let bundled = match driver {
                #[cfg(bundled_vigembus)]
                Driver::ViGEmBus => true,
                #[cfg(bundled_hidhide)]
                Driver::HidHide => true,
                #[allow(unreachable_patterns)]
                _ => false,
            };
            if bundled {
                assert_eq!(sha256_hex(&driver.installer().unwrap()), driver.sha256());
            }
        }
    }
}
