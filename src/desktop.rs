//! Desktop mode: with no game in front and the launcher behind, the controller works the PC.
//! Left stick moves the mouse, right stick scrolls, Cross / A clicks, Circle / B right-clicks,
//! Square / X opens Windows' on-screen keyboard, Triangle / Y is Enter, the D-pad gives the
//! arrow keys and L1 / R1 go back / forward (browsers, Explorer).
//!
//! A full-screen window in front is taken for a game and left alone, like launcher games.

use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    SendInput, VK_BROWSER_BACK, VK_BROWSER_FORWARD, VK_DOWN, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};

/// What each mapped button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    LeftClick,
    RightClick,
    Keyboard,
    Key(u16),
    /// A key that repeats while held (the arrows).
    RepeatKey(u16),
}

/// The mapped buttons, in the order `Pad::buttons` reports them.
pub const MAP: [Out; 9] = [
    Out::LeftClick,               // south: Cross / A
    Out::RightClick,              // east: Circle / B
    Out::Keyboard,                // west: Square / X
    Out::Key(VK_RETURN),          // north: Triangle / Y
    Out::RepeatKey(VK_UP),        // D-pad
    Out::RepeatKey(VK_DOWN),
    Out::RepeatKey(VK_LEFT),
    Out::RepeatKey(VK_RIGHT),
    Out::Key(VK_BROWSER_BACK),    // L1 / LB (R1 below)
];
pub const FORWARD: Out = Out::Key(VK_BROWSER_FORWARD);

/// One poll of the controllers: buttons in MAP order plus R1, and the sticks (SDL axes: y down).
#[derive(Clone, Copy, Debug, Default)]
pub struct Pad {
    pub buttons: [bool; 10],
    pub left: (i16, i16),
    pub right: (i16, i16),
}

const DEAD_ZONE: f32 = 7_000.0;
/// Pointer speed at full tilt, in pixels per second.
const MOUSE_SPEED: f32 = 1_600.0;
/// Scrolling at full tilt, in wheel units per second (120 = one notch).
const SCROLL_SPEED: f32 = 1_800.0;
const REPEAT_DELAY: Duration = Duration::from_millis(380);
const REPEAT_INTERVAL: Duration = Duration::from_millis(70);

#[derive(Default)]
pub struct Desktop {
    active: bool,
    held: [bool; 10],
    last: Option<Instant>,
    /// Sub-pixel pointer and scroll movement not sent yet.
    moved: (f32, f32),
    scrolled: (f32, f32),
    repeat_at: Option<Instant>,
}

impl Desktop {
    pub fn active(&self) -> bool {
        self.active
    }

    /// Called every poll: `pad` is None while desktop mode is off (a game or the launcher is in
    /// front). Buttons held when it turns on are ignored until released.
    pub fn update(&mut self, pad: Option<Pad>, now: Instant) {
        let Some(pad) = pad else {
            if self.active {
                self.release_all();
                *self = Desktop::default();
            }
            return;
        };
        if !self.active {
            *self = Desktop {
                active: true,
                held: pad.buttons,
                last: Some(now),
                ..Desktop::default()
            };
            return;
        }
        let dt = self
            .last
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(0.05));
        self.last = Some(now);

        let (mx, my) = (speed(pad.left.0) * MOUSE_SPEED * dt, speed(pad.left.1) * MOUSE_SPEED * dt);
        self.moved.0 += mx;
        self.moved.1 += my;
        let (dx, dy) = (self.moved.0.trunc(), self.moved.1.trunc());
        if dx != 0.0 || dy != 0.0 {
            self.moved.0 -= dx;
            self.moved.1 -= dy;
            send(&[mouse(MOUSEEVENTF_MOVE, dx as i32, dy as i32, 0)]);
        }
        // Stick up scrolls up (the wheel's positive direction).
        self.scrolled.0 += speed(pad.right.0) * SCROLL_SPEED * dt;
        self.scrolled.1 -= speed(pad.right.1) * SCROLL_SPEED * dt;
        let (sx, sy) = (self.scrolled.0.trunc(), self.scrolled.1.trunc());
        if sy != 0.0 {
            self.scrolled.1 -= sy;
            send(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, sy as i32)]);
        }
        if sx != 0.0 {
            self.scrolled.0 -= sx;
            send(&[mouse(MOUSEEVENTF_HWHEEL, 0, 0, sx as i32)]);
        }

        for (i, &down) in pad.buttons.iter().enumerate() {
            if down != self.held[i] {
                press(output(i), down);
                if down && matches!(output(i), Out::RepeatKey(_)) {
                    self.repeat_at = Some(now + REPEAT_DELAY);
                }
            }
        }
        self.held = pad.buttons;
        // The newest arrow held repeats, like a held keyboard key.
        if let Some(at) = self.repeat_at {
            let arrow = (0..self.held.len())
                .rev()
                .find(|&i| self.held[i] && matches!(output(i), Out::RepeatKey(_)));
            match arrow {
                Some(i) if now >= at => {
                    press(output(i), true);
                    self.repeat_at = Some(now + REPEAT_INTERVAL);
                }
                Some(_) => {}
                None => self.repeat_at = None,
            }
        }
    }

    fn release_all(&mut self) {
        for (i, &down) in self.held.iter().enumerate() {
            if down {
                press(output(i), false);
            }
        }
    }
}

fn output(index: usize) -> Out {
    MAP.get(index).copied().unwrap_or(FORWARD)
}

/// A stick axis as -1..1 past the dead zone, curved so small tilts move finely.
pub fn speed(value: i16) -> f32 {
    let magnitude = (value as f32).abs();
    if magnitude <= DEAD_ZONE {
        return 0.0;
    }
    let t = ((magnitude - DEAD_ZONE) / (32_767.0 - DEAD_ZONE)).min(1.0);
    (t * t).copysign(value as f32)
}

fn press(out: Out, down: bool) {
    match out {
        Out::LeftClick => send(&[mouse(
            if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP },
            0,
            0,
            0,
        )]),
        Out::RightClick => send(&[mouse(
            if down { MOUSEEVENTF_RIGHTDOWN } else { MOUSEEVENTF_RIGHTUP },
            0,
            0,
            0,
        )]),
        Out::Keyboard => {
            if down {
                toggle_on_screen_keyboard();
            }
        }
        Out::Key(vk) | Out::RepeatKey(vk) => send(&[key(vk, !down)]),
    }
}

fn mouse(flags: u32, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as _,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key(vk: u16, up: bool) -> INPUT {
    let extended = matches!(vk, VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT);
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) {
    // SAFETY: the slice holds fully initialised INPUT values for the length given.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
}

/// Opens Windows' on-screen keyboard, or closes it when it is open.
fn toggle_on_screen_keyboard() {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PostMessageW, SC_CLOSE, SW_SHOWNORMAL, WM_SYSCOMMAND,
    };
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let class = wide("OSKMainClass");
    // SAFETY: NUL-terminated strings that outlive the calls.
    unsafe {
        let window = FindWindowW(class.as_ptr(), std::ptr::null());
        if !window.is_null() {
            PostMessageW(window, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
            return;
        }
        // The shell, not CreateProcess: osk.exe asks for UI access, which only it grants.
        let verb = wide("open");
        let file = wide("osk.exe");
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// A full-screen window is in front (a game, a video): desktop mode leaves it alone. The
/// desktop itself and the taskbar don't count.
pub fn full_screen_in_front() -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect,
    };
    // SAFETY: plain queries into locals sized for them.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..len]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(window, &mut rect) == 0 {
            return false;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        covers(
            (rect.left, rect.top, rect.right, rect.bottom),
            (
                info.rcMonitor.left,
                info.rcMonitor.top,
                info.rcMonitor.right,
                info.rcMonitor.bottom,
            ),
        )
    }
}

/// The window rectangle covers the whole monitor (left, top, right, bottom).
fn covers(window: (i32, i32, i32, i32), monitor: (i32, i32, i32, i32)) -> bool {
    window.0 <= monitor.0 && window.1 <= monitor.1 && window.2 >= monitor.2 && window.3 >= monitor.3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticks_have_a_dead_zone_and_a_fine_start() {
        assert_eq!(speed(0), 0.0);
        assert_eq!(speed(6_000), 0.0);
        assert_eq!(speed(-6_000), 0.0);
        assert_eq!(speed(32_767), 1.0);
        assert_eq!(speed(-32_768), -1.0);
        let half = speed(20_000);
        assert!(half > 0.0 && half < 0.5, "{half}");
        assert_eq!(speed(-20_000), -half);
    }

    #[test]
    fn only_windows_covering_the_screen_count_as_full_screen() {
        let monitor = (0, 0, 1920, 1080);
        assert!(covers((0, 0, 1920, 1080), monitor));
        assert!(covers((-8, -8, 1928, 1088), monitor));
        // Maximised: the taskbar stays visible.
        assert!(!covers((-8, -8, 1928, 1040), monitor));
        assert!(!covers((100, 100, 900, 700), monitor));
    }

    #[test]
    fn buttons_held_when_it_turns_on_do_nothing_until_released() {
        let mut desktop = Desktop::default();
        let now = Instant::now();
        // Neutral sticks and no button change: nothing is sent.
        desktop.update(Some(Pad::default()), now);
        assert!(desktop.active());
        desktop.update(None, now);
        assert!(!desktop.active());
        let mut held = Pad::default();
        held.buttons[2] = true;
        desktop.update(Some(held), now);
        assert!(desktop.held[2]);
    }
}
