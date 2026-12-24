//! Picks a color anywhere on the Windows screen, with a magnifier beside the pointer.

use std::{
    cell::Cell,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
    Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
        GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::VK_ESCAPE,
        WindowsAndMessaging::{
            CallNextHookEx, CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos,
            GetMessageW, HC_ACTION, HHOOK, HOOKPROC, KBDLLHOOKSTRUCT, LLKHF_UP, MSG,
            MSLLHOOKSTRUCT, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
            SetTimer, SetWindowDisplayAffinity, SetWindowPos, SetWindowsHookExW, ShowWindow,
            ULW_ALPHA, UnhookWindowsHookEx, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE,
            WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOWS_HOOK_ID, WM_LBUTTONDOWN, WM_LBUTTONUP,
            WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
};

use super::Sample;

/// Screen pixels shown on each side of the center one.
const RADIUS: i32 = 7;
const CELLS: i32 = RADIUS * 2 + 1;
const CENTER: usize = (RADIUS * CELLS + RADIUS) as usize;

// Sizes at 96 DPI.
const CELL: i32 = 8;
const LINE: i32 = 1;
const GAP: i32 = 24;

const DARK: u32 = 0x202020;
const LIGHT: u32 = 0xffffff;

const TICK_MS: u32 = 15;

pub const AVAILABLE: bool = true;

/// Dropping it cancels the sampling and removes the hooks.
pub struct Sampler {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take()
            // `report` may own the sampler, and a thread cannot join itself.
            && thread.thread().id() != thread::current().id()
        {
            thread.join().ok();
        }
    }
}

static RUNNING: AtomicBool = AtomicBool::new(false);

struct Running;

impl Running {
    fn claim() -> Option<Self> {
        (!RUNNING.swap(true, Ordering::AcqRel)).then_some(Self)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Starts sampling on its own thread. `report` is called on that thread. None if it is already
/// running or a hook cannot be installed.
///
/// Dropping the sampler waits for the thread, so `report` must not wait for the thread that drops it.
pub fn start(report: impl Fn(Sample) + Send + 'static) -> Option<Sampler> {
    let running = Running::claim()?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let (ready, started) = mpsc::channel();
    let thread = thread::Builder::new()
        .name("color sampler".into())
        .spawn(move || {
            // Everything is released before the last report, so it may start another sampling.
            let outcome = {
                let _running = running;
                let Some(mut session) = Session::open() else {
                    return;
                };
                ready.send(()).ok();
                session.watch(&report, &stopped)
            };
            if let Some(outcome) = outcome
                && !stopped.load(Ordering::Acquire)
            {
                report(outcome);
            }
        })
        .ok()?;
    started.recv().ok()?;
    Some(Sampler {
        stop,
        thread: Some(thread),
    })
}

// Hooks

#[derive(Clone, Copy, PartialEq)]
enum Trigger {
    Left,
    Right,
    Escape,
}

/// The press that ends the sampling.
#[derive(Clone, Copy)]
struct Press {
    trigger: Trigger,
    at: POINT,
    released: bool,
}

thread_local! {
    // Windows calls low-level hooks on the thread that installed them.
    static PRESS: Cell<Option<Press>> = const { Cell::new(None) };
}

/// True when the event belongs to the press that ends the sampling and must be swallowed.
fn claim(trigger: Trigger, down: bool, at: POINT) -> bool {
    match PRESS.get() {
        None if down => {
            PRESS.set(Some(Press {
                trigger,
                at,
                released: false,
            }));
            true
        }
        Some(press) if press.trigger == trigger && !press.released => {
            PRESS.set(Some(Press {
                released: !down,
                ..press
            }));
            true
        }
        _ => false,
    }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    let button = match message as u32 {
        WM_LBUTTONDOWN => Some((Trigger::Left, true)),
        WM_LBUTTONUP => Some((Trigger::Left, false)),
        WM_RBUTTONDOWN => Some((Trigger::Right, true)),
        WM_RBUTTONUP => Some((Trigger::Right, false)),
        _ => None,
    };
    if code == HC_ACTION as i32
        && let Some((trigger, down)) = button
    {
        // SAFETY: for HC_ACTION, Windows passes a valid MSLLHOOKSTRUCT.
        let at = unsafe { (*(event as *const MSLLHOOKSTRUCT)).pt };
        if claim(trigger, down, at) {
            return 1;
        }
    }
    // SAFETY: forwards the arguments Windows passed to this hook.
    unsafe { CallNextHookEx(null_mut(), code, message, event) }
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, Windows passes a valid KBDLLHOOKSTRUCT.
        let key = unsafe { *(event as *const KBDLLHOOKSTRUCT) };
        if key.vkCode == u32::from(VK_ESCAPE)
            && claim(Trigger::Escape, key.flags & LLKHF_UP == 0, POINT::default())
        {
            return 1;
        }
    }
    // SAFETY: forwards the arguments Windows passed to this hook.
    unsafe { CallNextHookEx(null_mut(), code, message, event) }
}

struct Hook(HHOOK);

impl Hook {
    fn install(kind: WINDOWS_HOOK_ID, procedure: HOOKPROC) -> Option<Self> {
        // SAFETY: the procedure lives in this module, which outlives the hook.
        let hook = unsafe { SetWindowsHookExW(kind, procedure, GetModuleHandleW(null()), 0) };
        (!hook.is_null()).then_some(Self(hook))
    }
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the hook.
        unsafe { UnhookWindowsHookEx(self.0) };
    }
}

// Message loop

struct Session {
    // Dropped first, so input is free again before anything else is cleaned up.
    _hooks: [Hook; 2],
    lens: Lens,
}

impl Session {
    fn open() -> Option<Self> {
        // SAFETY: changes only this thread, before it creates a window or reads a coordinate.
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let lens = Lens::new()?;
        Some(Self {
            _hooks: [
                Hook::install(WH_MOUSE_LL, Some(on_mouse))?,
                Hook::install(WH_KEYBOARD_LL, Some(on_key))?,
            ],
            lens,
        })
    }

    /// Runs until a press ends the sampling and is released. None when it was stopped.
    fn watch(&mut self, report: &impl Fn(Sample), stop: &AtomicBool) -> Option<Sample> {
        let mut shown = None;
        let mut outcome = None;
        let mut message = MSG::default();
        // SAFETY: `message` is valid for writes, and this thread owns the queue.
        while unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } > 0 {
            if message.message != WM_TIMER {
                // SAFETY: GetMessageW filled `message`.
                unsafe { DispatchMessageW(&message) };
                continue;
            }
            if stop.load(Ordering::Acquire) {
                return None;
            }
            let Some(press) = PRESS.get() else {
                if let Some(at) = pointer()
                    && self.lens.uncover(at)
                    && let Some(color) = self.lens.read(at)
                {
                    self.lens.show(at);
                    if shown.replace(color) != Some(color) {
                        report(Sample::Moved(color));
                    }
                }
                continue;
            };
            if outcome.is_none() {
                outcome = Some(match press.trigger {
                    Trigger::Left if !self.lens.uncover(press.at) => continue,
                    Trigger::Left => self
                        .lens
                        .read(press.at)
                        .map_or(Sample::Cancelled, Sample::Picked),
                    Trigger::Right | Trigger::Escape => Sample::Cancelled,
                });
                self.lens.hide();
            }
            // The hooks stay until the release, so the app under the pointer never sees it.
            if press.released {
                return outcome;
            }
        }
        Some(Sample::Cancelled)
    }
}

fn pointer() -> Option<POINT> {
    let mut at = POINT::default();
    // SAFETY: `at` is valid for writes.
    (unsafe { GetCursorPos(&mut at) } != 0).then_some(at)
}

// Magnifier

struct Window(HWND);

impl Window {
    /// Windows' own STATIC class saves registering one that could outlive the sampling.
    fn new() -> Option<Self> {
        // SAFETY: the class and title are static strings, and the other pointers may be null.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE,
                windows_sys::w!("STATIC"),
                windows_sys::w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        (!window.is_null()).then_some(Self(window))
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: this thread created the window. Its timer goes with it.
        unsafe { DestroyWindow(self.0) };
    }
}

struct Lens {
    window: Window,
    /// The screen pixels around the pointer.
    patch: Surface,
    face: Option<Surface>,
    /// Where the window is on screen, while it is visible.
    area: Option<RECT>,
}

impl Lens {
    fn new() -> Option<Self> {
        let window = Window::new()?;
        // SAFETY: the window belongs to this thread, and no timer procedure is passed.
        if unsafe { SetTimer(window.0, 1, TICK_MS, None) } == 0 {
            return None;
        }
        // Windows before 10 2004 lacks this. `uncover` keeps the window out of the patch there.
        // SAFETY: the window belongs to this process.
        unsafe { SetWindowDisplayAffinity(window.0, WDA_EXCLUDEFROMCAPTURE) };
        Some(Self {
            window,
            patch: Surface::new(CELLS, CELLS)?,
            face: None,
            area: None,
        })
    }

    /// True when the pixels around `at` can be read. Otherwise the window moves off them, and they
    /// can be read on a later tick, once the screen has been redrawn.
    fn uncover(&mut self, at: POINT) -> bool {
        let Some(area) = self.area else { return true };
        if area.left > at.x + RADIUS
            || area.right <= at.x - RADIUS
            || area.top > at.y + RADIUS
            || area.bottom <= at.y - RADIUS
        {
            return true;
        }
        let area = Screen::at(at).beside(at, area.right - area.left);
        // SAFETY: the window belongs to this thread.
        unsafe {
            SetWindowPos(
                self.window.0,
                null_mut(),
                area.left,
                area.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        self.area = Some(area);
        false
    }

    /// Copies the pixels around `at` and returns the one under it.
    fn read(&mut self, at: POINT) -> Option<[u8; 3]> {
        // Pixels beyond the desktop are not copied and would keep their last color.
        self.patch.pixels().fill(0);
        let screen = ScreenDc::new()?;
        // SAFETY: both device contexts are alive, and the patch is CELLS wide and high.
        let copied = unsafe {
            BitBlt(
                self.patch.dc,
                0,
                0,
                CELLS,
                CELLS,
                screen.0,
                at.x - RADIUS,
                at.y - RADIUS,
                SRCCOPY,
            )
        };
        if copied == 0 {
            return None;
        }
        let [blue, green, red, _] = self.patch.pixels()[CENTER].to_le_bytes();
        Some([red, green, blue])
    }

    /// Draws the pixels last read beside `at`.
    fn show(&mut self, at: POINT) {
        let screen = Screen::at(at);
        let (cell, line) = (screen.scaled(CELL), screen.scaled(LINE));
        let side = CELLS * cell + line * 4;
        if self.face.as_ref().is_none_or(|face| face.width != side) {
            self.face = Surface::new(side, side);
        }
        let Some(face) = &mut self.face else { return };
        paint(face.pixels(), self.patch.pixels(), side, cell, line);

        let area = screen.beside(at, side);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: the window and the surface belong to this thread, and the surface has this size.
        unsafe {
            UpdateLayeredWindow(
                self.window.0,
                null_mut(),
                &POINT {
                    x: area.left,
                    y: area.top,
                },
                &SIZE { cx: side, cy: side },
                face.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
            if self.area.is_none() {
                ShowWindow(self.window.0, SW_SHOWNOACTIVATE);
            }
        }
        self.area = Some(area);
    }

    fn hide(&mut self) {
        // SAFETY: the window belongs to this thread.
        unsafe { ShowWindow(self.window.0, SW_HIDE) };
        self.area = None;
    }
}

/// Fills `face` with the enlarged patch, a border, and a ring around the center pixel. Both are a
/// dark and a light line, so they show on any color.
fn paint(face: &mut [u32], patch: &[u32], side: i32, cell: i32, line: i32) {
    let border = line * 2;
    let near = border + RADIUS * cell;
    let far = near + cell - 1;
    for (index, pixel) in face.iter_mut().enumerate() {
        let (x, y) = (index as i32 % side, index as i32 / side);
        let edge = x.min(y).min(side - 1 - x).min(side - 1 - y);
        let ring = (near - x).max(x - far).max(near - y).max(y - far);
        let color = if edge < line {
            DARK
        } else if edge < border || (1..=line).contains(&ring) {
            LIGHT
        } else if (line + 1..=line * 2).contains(&ring) {
            DARK
        } else {
            let (column, row) = ((x - border) / cell, (y - border) / cell);
            patch[(row * CELLS + column) as usize] & 0xffffff
        };
        *pixel = 0xff000000 | color;
    }
}

/// The monitor under a point.
struct Screen {
    area: RECT,
    dpi: i32,
}

impl Screen {
    fn at(point: POINT) -> Self {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..MONITORINFO::default()
        };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: the out pointers are valid, and MONITOR_DEFAULTTONEAREST always finds a monitor.
        unsafe {
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &mut info);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        Self {
            area: info.rcMonitor,
            dpi: dpi as i32,
        }
    }

    fn scaled(&self, size: i32) -> i32 {
        (size * self.dpi / 96).max(size)
    }

    /// A square below and right of `at`, on the other side where the monitor ends. It is apart from
    /// `at` on both axes, so it never covers the pixels being read.
    fn beside(&self, at: POINT, side: i32) -> RECT {
        let gap = self.scaled(GAP);
        let place = |at: i32, end: i32| {
            if at + gap + side <= end {
                at + gap
            } else {
                at - gap - side
            }
        };
        let (left, top) = (place(at.x, self.area.right), place(at.y, self.area.bottom));
        RECT {
            left,
            top,
            right: left + side,
            bottom: top + side,
        }
    }
}

// GDI

struct ScreenDc(HDC);

impl ScreenDc {
    fn new() -> Option<Self> {
        // SAFETY: a null window asks for the whole virtual screen.
        let dc = unsafe { GetDC(null_mut()) };
        (!dc.is_null()).then_some(Self(dc))
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: the context came from GetDC with a null window on this thread.
        unsafe { ReleaseDC(null_mut(), self.0) };
    }
}

/// A 32-bit bitmap, top row first, selected into its own device context.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut bits = null_mut();
        // SAFETY: `info` describes the bitmap, and a failed bitmap frees the context made for it.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                previous: SelectObject(dc, bitmap),
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the bitmap owns width × height pixels until it is dropped. GDI batches its
        // drawing, and the flush finishes it before the pixels are touched.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.width * self.height) as usize)
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: this is the only owner. A bitmap must leave its context before it is deleted.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
