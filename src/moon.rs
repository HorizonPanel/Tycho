mod panel;
mod render;
use crate::{astro, clock, now, phase_name, platform};
pub use panel::Panel;
pub use render::thumbnail;
use render::{H, W};
use std::{
    cell::RefCell,
    io,
    process::{Child, Command},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::*,
        },
    },
};

const CLASS: *const u16 = w!("Tycho.LunarCycle");
#[derive(Default)]
pub struct Launcher(Option<Child>);
impl Launcher {
    pub fn open(&mut self) -> io::Result<()> {
        if let Some(child) = &mut self.0 {
            if child.try_wait()?.is_none() {
                unsafe {
                    let hwnd = FindWindowW(CLASS, null());
                    if !hwnd.is_null() {
                        ShowWindow(hwnd, SW_RESTORE);
                        SetForegroundWindow(hwnd);
                    }
                }
                return Ok(());
            }
        }
        self.0 = Some(
            Command::new(std::env::current_exe()?)
                .arg("--moon")
                .spawn()?,
        );
        Ok(())
    }
}
struct Model {
    bg: Vec<u32>,
    stops: [i64; 5],
    cursor: f64,
    playing: bool,
    live: bool,
    drag: bool,
    tab: usize,
    last: Instant,
}
impl Model {
    fn new(t: i64) -> Self {
        let (_, _, age, _) = astro::phase(t);
        let start = t - (age * 86400.).round() as i64;
        let (_, _, _, next) = astro::phase(start + 60);
        let mut stops = [start; 5];
        for (i, (_, v)) in next.into_iter().enumerate() {
            stops[i + 1] = v
        }
        Self {
            bg: render::sky(),
            stops,
            cursor: t as f64,
            live: true,
            playing: false,
            drag: false,
            tab: 0,
            last: Instant::now(),
        }
    }
    fn time(&self) -> i64 {
        self.cursor.round() as i64
    }
    fn position(&self) -> f64 {
        let i = self
            .stops
            .partition_point(|&s| s as f64 <= self.cursor)
            .saturating_sub(1)
            .min(3);
        (i as f64
            + (self.cursor - self.stops[i] as f64) / (self.stops[i + 1] - self.stops[i]) as f64)
            / 4.
    }
    fn seek(&mut self, p: f64) {
        let x = p.clamp(0., 1.) * 4.;
        let i = (x as usize).min(3);
        self.cursor =
            self.stops[i] as f64 + (x - i as f64) * (self.stops[i + 1] - self.stops[i]) as f64;
        self.live = false;
        self.playing = false;
    }
    fn toggle(&mut self) {
        self.playing = !self.playing;
        self.live = false;
        self.last = Instant::now();
    }
    fn down(&mut self, x: i32, y: i32) {
        self.drag = false;
        if (620..665).contains(&y) && (35..485).contains(&x) {
            self.tab = ((x - 35) / 150) as usize;
            if self.tab != 0 {
                self.playing = false;
            }
        } else if self.tab == 0 && (460..550).contains(&y) && (30..490).contains(&x) {
            self.drag = true;
            let p = (x - 52) as f64 / 416.;
            self.seek(if y < 501 { (p * 4.).round() / 4. } else { p });
        } else if self.tab == 0 && (564..606).contains(&y) {
            match x {
                46..=254 => self.toggle(),
                266..=474 => self.key(36),
                _ => (),
            }
        }
    }
    fn key(&mut self, key: usize) {
        match key {
            32 if self.tab == 0 => self.toggle(),
            36 => {
                let tab = self.tab;
                *self = Self::new(now());
                self.tab = tab;
            }
            37 | 39 => {
                self.cursor = (self.cursor + if key == 37 { -86400. } else { 86400. })
                    .clamp(self.stops[0] as f64, self.stops[4] as f64);
                self.live = false;
                self.playing = false;
            }
            _ => (),
        }
    }
    fn tick(&mut self) -> bool {
        if self.playing {
            let duration = (self.stops[4] - self.stops[0]) as f64;
            let dt = self.last.elapsed().as_secs_f64();
            self.last = Instant::now();
            self.cursor = self.stops[0] as f64
                + (self.cursor - self.stops[0] as f64 + dt * duration / 24.).rem_euclid(duration);
            return true;
        }
        if self.live && self.time() / 60 != now() / 60 {
            self.key(36);
            return true;
        }
        false
    }
}

// A top-down DIB keeps all GDI text and the shaded disk in one frame.
unsafe fn frame(m: &Model, draw: impl FnOnce(HDC, &[u32])) {
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return;
    }
    let mut info = BITMAPINFO::default();
    let h = &mut info.bmiHeader;
    h.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    h.biWidth = W as i32;
    h.biHeight = -(H as i32);
    h.biPlanes = 1;
    h.biBitCount = 32;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bitmap.is_null() {
        let old = SelectObject(dc, bitmap);
        render::paint(dc, std::slice::from_raw_parts_mut(bits.cast(), W * H), m);
        GdiFlush();
        draw(dc, std::slice::from_raw_parts(bits.cast(), W * H));
        SelectObject(dc, old);
        DeleteObject(bitmap);
    }
    DeleteDC(dc);
}
thread_local! {static STATE:RefCell<Model>=RefCell::new(Model::new(now()));}
unsafe fn refresh(hwnd: HWND) {
    let delay = STATE.with(|s| if s.borrow().playing { 33 } else { 1000 });
    SetTimer(hwnd, 1, delay, None);
    InvalidateRect(hwnd, null(), 0);
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let x = l as i16 as i32;
    let y = (l >> 16) as i16 as i32;
    match msg {
        WM_CREATE => refresh(hwnd),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| {
                frame(&s.borrow(), |mem, _| {
                    BitBlt(dc, 0, 0, W as i32, H as i32, mem, 0, 0, SRCCOPY);
                })
            });
            EndPaint(hwnd, &ps);
        }
        WM_TIMER => {
            if IsIconic(hwnd) == 0 && STATE.with(|s| s.borrow_mut().tick()) {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            if STATE.with(|s| {
                let mut m = s.borrow_mut();
                m.down(x, y);
                m.drag
            }) {
                SetCapture(hwnd);
            }
            refresh(hwnd);
        }
        WM_MOUSEMOVE => {
            if STATE.with(|s| s.borrow().drag) {
                STATE.with(|s| s.borrow_mut().seek((x - 52) as f64 / 416.));
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_CAPTURECHANGED | WM_LBUTTONUP => {
            STATE.with(|s| s.borrow_mut().drag = false);
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
        }
        WM_KEYDOWN | WM_MOUSEWHEEL => {
            let key = if msg == WM_MOUSEWHEEL {
                if (w >> 16) as i16 > 0 {
                    39
                } else {
                    37
                }
            } else {
                w
            };
            if key == 27 {
                DestroyWindow(hwnd);
                return 0;
            }
            STATE.with(|s| s.borrow_mut().key(key));
            refresh(hwnd);
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}
fn create() -> io::Result<HWND> {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(io::Error::last_os_error());
        }
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut area = RECT {
            left: 0,
            top: 0,
            right: W as i32,
            bottom: H as i32,
        };
        AdjustWindowRect(&mut area, style, 0);
        let hwnd = CreateWindowExW(
            0,
            CLASS,
            w!("Tycho   ·   Лунный цикл"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            area.right - area.left,
            area.bottom - area.top,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(hwnd)
    }
}
pub fn run() -> io::Result<()> {
    let hwnd = create()?;
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                0 => break,
                -1 => return Err(io::Error::last_os_error()),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    Ok(())
}

#[test]
fn lunar_cycle() {
    let mut m = Model::new(1712604060);
    assert!(m
        .stops
        .windows(2)
        .all(|p| (6 * 86400..9 * 86400).contains(&(p[1] - p[0]))));
    for (i, k) in [0., 0.5, 1., 0.5, 0.].into_iter().enumerate() {
        let p = i as f64 / 4.;
        m.seek(p);
        assert!((m.position() - p).abs() < 1e-6);
        assert!((astro::light(m.time()).0 - k).abs() < 0.004);
        unsafe {
            frame(&m, |_, pixels| {
                let left = pixels[210 * W + 180] & 255;
                let right = pixels[210 * W + 340] & 255;
                match i {
                    0 | 4 => assert!(left < 90 && right < 90),
                    1 => assert!(left < 90 && right > 90),
                    2 => assert!(left > 90 && right > 90),
                    _ => assert!(left > 90 && right < 90),
                }
            })
        }
    }
}
#[test]
#[ignore]
fn preview() {
    use std::io::Write;
    let mut file = std::fs::File::create("target/preview.bgra").unwrap();
    let mut m = Model::new(now());
    for i in 0..240 {
        m.cursor = m.stops[0] as f64 + (m.stops[4] - m.stops[0]) as f64 * i as f64 / 240.;
        m.playing = true;
        unsafe {
            frame(&m, |_, pixels| {
                file.write_all(std::slice::from_raw_parts(
                    pixels.as_ptr().cast(),
                    W * H * 4,
                ))
                .unwrap()
            })
        }
    }
}

#[test]
fn controls() {
    let hwnd = create().unwrap();
    unsafe {
        SendMessageW(hwnd, WM_KEYDOWN, 32, 0);
        assert!(STATE.with(|s| s.borrow().playing));
        SendMessageW(hwnd, WM_LBUTTONDOWN, 0, (484 << 16) | 260);
        SendMessageW(hwnd, WM_LBUTTONUP, 0, (484 << 16) | 260);
        STATE.with(|s| {
            let m = s.borrow();
            assert!(!m.playing && !m.live && !m.drag);
            assert_eq!(m.time(), m.stops[2]);
        });
        SendMessageW(hwnd, WM_KEYDOWN, 36, 0);
        assert!(STATE.with(|s| s.borrow().live));
        DestroyWindow(hwnd);
    }
}
