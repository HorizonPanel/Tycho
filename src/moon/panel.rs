use super::*;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::System::Memory::*;

struct Mapping {
    handle: HANDLE,
    token: u64,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}
impl Mapping {
    fn new() -> Option<Self> {
        let token = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64;
        let name: Vec<u16> = format!(r"Local\Horizon.Widget.{}.{token}", std::process::id())
            .encode_utf16()
            .chain([0])
            .collect();
        let size = (1 + W * H) * 4;
        unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                null(),
                PAGE_READWRITE,
                0,
                size as u32,
                name.as_ptr(),
            );
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size);
            if view.Value.is_null() {
                CloseHandle(handle);
                return None;
            }
            Some(Self {
                handle,
                token,
                view,
            })
        }
    }
    fn publish(&self, m: &Model) {
        unsafe {
            frame(m, |_, pixels| {
                let seq = &*self.view.Value.cast::<AtomicU32>();
                seq.fetch_add(1, Ordering::SeqCst);
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr(),
                    self.view.Value.cast::<u32>().add(1),
                    pixels.len(),
                );
                seq.fetch_add(1, Ordering::SeqCst);
            })
        }
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(self.view);
            CloseHandle(self.handle);
        }
    }
}

pub struct Panel {
    mapping: Option<Mapping>,
    visible: bool,
    dirty: bool,
    hwnd: HWND,
    last: Instant,
}
impl Panel {
    pub fn new() -> Self {
        let mapping = Mapping::new();
        if let Some(map) = &mapping {
            STATE.with(|s| map.publish(&s.borrow()));
        }
        Self {
            mapping,
            visible: false,
            dirty: false,
            hwnd: null_mut(),
            last: Instant::now(),
        }
    }
    pub fn widget(&self, mut w: crate::Widget) -> crate::Widget {
        w.canvas = self.mapping.as_ref().map(|map| crate::client::Canvas {
            width: W,
            height: H,
            token: map.token,
            action: "moon",
        });
        w
    }
    pub fn delay(&self) -> u64 {
        if self.visible || !self.hwnd.is_null() {
            15
        } else {
            80
        }
    }
    pub fn event(&mut self, text: &str) {
        match text {
            "open" => {
                if !self.hwnd.is_null() {
                    unsafe {
                        DestroyWindow(self.hwnd);
                    }
                    self.hwnd = null_mut();
                }
                self.visible = true;
                STATE.with(|s| s.borrow_mut().last = Instant::now());
            }
            "hide" => {
                self.visible = false;
                STATE.with(|s| s.borrow_mut().drag = false);
            }
            "detach" if self.visible => {
                if let Ok(hwnd) = create() {
                    self.visible = false;
                    self.hwnd = hwnd;
                    #[cfg(not(test))]
                    unsafe {
                        show_at_cursor(hwnd);
                    }
                }
            }
            _ if self.visible => STATE.with(|s| {
                let mut m = s.borrow_mut();
                let mut args = text.split_ascii_whitespace();
                let op = args.next();
                let mut number = || args.next()?.parse::<i32>().ok();
                match (op, number(), number()) {
                    (Some("down"), Some(x), Some(y))
                        if (0..W as i32).contains(&x) && (0..H as i32).contains(&y) =>
                    {
                        m.down(x, y)
                    }
                    (Some("move"), Some(x), _) if m.drag => {
                        m.seek((x.clamp(0, W as i32) - 52) as f64 / 416.)
                    }
                    (Some("up"), _, _) => m.drag = false,
                    (Some("key"), Some(k), _) => m.key(k as usize),
                    _ => return,
                }
            }),
            _ => return,
        }
        self.dirty = true;
    }
    /// Ending the widget connection must not close a user's detached window.
    pub fn finish_detached(&mut self) {
        while !self.hwnd.is_null() {
            self.pump();
            std::thread::sleep(std::time::Duration::from_millis(self.delay()));
        }
    }
    pub fn pump(&mut self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !self.hwnd.is_null() && IsWindow(self.hwnd) == 0 {
                self.hwnd = null_mut();
            }
        }
        if self.visible && (self.dirty || self.last.elapsed().as_millis() >= 30) {
            STATE.with(|s| {
                let mut m = s.borrow_mut();
                if m.tick() || self.dirty {
                    if let Some(map) = &self.mapping {
                        map.publish(&m);
                    }
                }
            });
            self.last = Instant::now();
            self.dirty = false;
        }
    }
}
#[cfg(not(test))]
unsafe fn show_at_cursor(hwnd: HWND) {
    let mut pt = POINT::default();
    let mut r = RECT::default();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetCursorPos(&mut pt) != 0
        && GetWindowRect(hwnd, &mut r) != 0
        && GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info) != 0
    {
        let a = info.rcWork;
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let x = (pt.x - w / 2).min(a.right - w).max(a.left);
        let y = (pt.y - 15).min(a.bottom - h).max(a.top);
        SetWindowPos(hwnd, HWND_TOP, x, y, 0, 0, SWP_NOSIZE);
    }
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) < 0 {
        PostMessageW(
            hwnd,
            WM_NCLBUTTONDOWN,
            HTCAPTION as usize,
            ((pt.y as u16 as usize) << 16 | pt.x as u16 as usize) as isize,
        );
    }
}
#[test]
fn inline_controls_and_detach() {
    let mut panel = Panel::new();
    let map = panel.mapping.as_ref().unwrap();
    let seq = map.view.Value.cast::<AtomicU32>();
    assert_eq!(unsafe { (*seq).load(Ordering::Acquire) }, 2);
    panel.event("open");
    panel.event("down 52 512");
    panel.event("move 260 512");
    panel.event("up");
    panel.pump();
    assert_eq!(unsafe { (*seq).load(Ordering::Acquire) }, 4);
    STATE.with(|s| {
        let m = s.borrow();
        assert_eq!(m.time(), m.stops[2]);
        assert!(!m.drag);
    });
    panel.event("down 150 584");
    panel.event("detach");
    assert!(!panel.hwnd.is_null() && !panel.visible);
    STATE.with(|s| {
        let m = s.borrow();
        assert!(m.playing);
        assert_eq!(m.time(), m.stops[2]);
    });
    panel.event("open");
    assert!(panel.hwnd.is_null() && panel.visible);
    for (x, tab) in [(260, 1), (410, 2), (110, 0)] {
        panel.event(&format!("down {x} 641"));
        panel.pump();
        STATE.with(|s| assert_eq!(s.borrow().tab, tab));
    }
    panel.event("hide");
    panel.event("key 36");
    STATE.with(|s| assert!(!s.borrow().live));
    panel.event("open");
    panel.event("detach");
    assert!(!panel.hwnd.is_null());
    unsafe {
        assert_ne!(PostMessageW(panel.hwnd, WM_CLOSE, 0, 0), 0);
    }
    panel.finish_detached();
    assert!(panel.hwnd.is_null());
}
