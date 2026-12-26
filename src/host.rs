//! Surface vidéo native. mpv y affiche ses images lui-même (Direct3D 11) : l'interface
//! n'est jamais redessinée au rythme de la vidéo.
//!
//! Deux fenêtres enfants emboîtées : `clip` définit la partie visible, `inner` la taille de
//! l'image. En plein écran, réduire `clip` seul découvre la barre de commandes sans que
//! l'image change de taille.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use eframe::egui;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    Click,
    DoubleClick,
    Move,
    Wheel(f32),
}

static INPUTS: Mutex<Vec<Input>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();
static LAST_POS: AtomicIsize = AtomicIsize::new(0);
/// Vrai quand la fenêtre se déplace en tirant l'image (mini-fenêtre).
pub static DRAG_WINDOW: AtomicBool = AtomicBool::new(false);
pub static HIDE_CURSOR: AtomicBool = AtomicBool::new(false);
/// Les mouvements de souris n'intéressent l'interface qu'en plein écran.
pub static WATCH_MOVES: AtomicBool = AtomicBool::new(false);

pub fn take_inputs() -> Vec<Input> {
    std::mem::take(&mut *INPUTS.lock().unwrap())
}

fn push(input: Input) {
    INPUTS.lock().unwrap().push(input);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_LBUTTONDOWN if DRAG_WINDOW.load(Relaxed) => {
                ReleaseCapture();
                SendMessageW(GetAncestor(hwnd, GA_ROOT), WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
            }
            WM_LBUTTONDOWN => push(Input::Click),
            WM_LBUTTONDBLCLK => push(Input::DoubleClick),
            WM_MOUSEMOVE => {
                // Windows renvoie des WM_MOUSEMOVE sans mouvement réel : comparer la position.
                if LAST_POS.swap(lp, Relaxed) != lp && WATCH_MOVES.load(Relaxed) {
                    push(Input::Move);
                }
            }
            WM_MOUSEWHEEL => push(Input::Wheel(((wp >> 16) as u16 as i16) as f32 / 120.0)),
            WM_SETCURSOR => {
                let hidden = HIDE_CURSOR.load(Relaxed);
                SetCursor(if hidden { std::ptr::null_mut() } else { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) });
                return 1;
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

pub struct Host {
    clip: HWND,
    inner: HWND,
    last: Option<([i32; 4], i32)>,
}

impl Host {
    pub fn new(parent: isize, ctx: &egui::Context) -> Self {
        let _ = CTX.set(ctx.clone());
        unsafe {
            let parent = parent as HWND;
            // Sans cela, l'interface repeindrait par-dessus la vidéo.
            let style = GetWindowLongPtrW(parent, GWL_STYLE);
            SetWindowLongPtrW(parent, GWL_STYLE, style | WS_CLIPCHILDREN as isize);

            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hbrBackground: GetStockObject(BLACK_BRUSH),
                lpszClassName: w!("ArloTVVideo"),
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
            let child = |parent: HWND, visible: u32| {
                CreateWindowExW(
                    0, w!("ArloTVVideo"), w!(""), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | visible,
                    0, 0, 16, 9, parent, std::ptr::null_mut(), instance, std::ptr::null(),
                )
            };
            let clip = child(parent, 0);
            let inner = child(clip, WS_VISIBLE);
            Self { clip, inner, last: None }
        }
    }

    pub fn video_window(&self) -> isize {
        self.inner as isize
    }

    /// Place l'image dans `rect` (en pixels) en masquant `hidden_bottom` pixels en bas.
    /// `None` masque la vidéo.
    pub fn place(&mut self, rect: Option<[i32; 4]>, hidden_bottom: i32) {
        let wanted = rect.map(|r| (r, hidden_bottom));
        if wanted == self.last {
            return;
        }
        unsafe {
            match wanted {
                None => {
                    ShowWindow(self.clip, SW_HIDE);
                }
                Some(([x, y, w, h], cut)) => {
                    SetWindowPos(self.inner, std::ptr::null_mut(), 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    SetWindowPos(
                        self.clip, std::ptr::null_mut(), x, y, w, (h - cut).max(1),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        }
        self.last = wanted;
    }
}

/// Barre de titre Windows aux couleurs de l'app (ancrage et ombres natifs conservés).
pub fn style_title_bar(window: isize, [r, g, b]: [u8; 3]) {
    let color: COLORREF = u32::from_le_bytes([r, g, b, 0]);
    let (dark, text): (i32, COLORREF) = (1, 0x00F4_F5F5);
    unsafe {
        let set = |attr: i32, value: *const std::ffi::c_void| {
            DwmSetWindowAttribute(window as HWND, attr as u32, value, 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, &raw const dark as _);
        set(DWMWA_CAPTION_COLOR, &raw const color as _);
        set(DWMWA_TEXT_COLOR, &raw const text as _);
    }
}

/// Zone de travail de l'écran principal, en pixels : [gauche, haut, droite, bas].
pub fn work_area() -> [i32; 4] {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &raw mut r as _, 0);
        [r.left, r.top, r.right, r.bottom]
    }
}
