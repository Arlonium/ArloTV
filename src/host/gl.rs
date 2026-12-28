//! Rendu de mpv sous macOS. Il n'y sait pas s'installer dans la fenêtre d'une autre app : son API
//! de rendu dessine donc dans notre contexte OpenGL, sur un thread réservé à la vidéo.

// Apple déconseille OpenGL au profit de Metal, que l'API de rendu de mpv ne propose pas.
#![allow(deprecated)]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::NonNull;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use libloading::Library;
use objc2::rc::{Retained, autoreleasepool};
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSOpenGLContext, NSOpenGLPFAAccelerated, NSOpenGLPFAAllowOfflineRenderers, NSOpenGLPFAColorSize, NSOpenGLPFADoubleBuffer,
    NSOpenGLPFAOpenGLProfile, NSOpenGLPixelFormat, NSOpenGLProfileVersion3_2Core, NSView,
};

type Handle = *mut c_void;

#[repr(C)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct InitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    ctx: *mut c_void,
}

#[repr(C)]
struct Framebuffer {
    fbo: c_int,
    w: c_int,
    h: c_int,
    format: c_int,
}

const PARAM_END: c_int = 0;
const PARAM_API_TYPE: c_int = 1;
const PARAM_INIT: c_int = 2;
const PARAM_FRAMEBUFFER: c_int = 3;
const PARAM_FLIP_Y: c_int = 4;
const PARAM_BLOCK: c_int = 12;
const UPDATE_FRAME: u64 = 1;

#[derive(Default)]
struct State {
    size: [i32; 2],
    /// mpv a une image, ou la taille a changé.
    updated: bool,
    resized: bool,
    quit: bool,
}

/// Contexte OpenGL de la vidéo, partagé entre l'interface (taille) et le thread de rendu.
pub struct Surface {
    context: Retained<NSOpenGLContext>,
    /// Tenu pendant qu'on dessine : macOS interdit de changer la taille en même temps.
    drawing: Mutex<()>,
    state: Mutex<State>,
    wake: Condvar,
}

// SAFETY : le contexte n'est utilisé qu'en tenant `drawing`, et sa vue ne change jamais.
unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

impl Surface {
    pub fn new(view: &NSView, mtm: MainThreadMarker) -> Option<Arc<Self>> {
        let mut attributes = [
            NSOpenGLPFAOpenGLProfile, NSOpenGLProfileVersion3_2Core, NSOpenGLPFAColorSize, 24,
            NSOpenGLPFAAccelerated, NSOpenGLPFADoubleBuffer, NSOpenGLPFAAllowOfflineRenderers, 0,
        ];
        let attributes = NonNull::from(&mut attributes).cast();
        let format = unsafe { NSOpenGLPixelFormat::initWithAttributes(NSOpenGLPixelFormat::alloc(), attributes) }?;
        let context = NSOpenGLContext::initWithFormat_shareContext(NSOpenGLContext::alloc(), &format, None)?;
        context.setView(Some(view), mtm);
        Some(Arc::new(Self { context, drawing: Mutex::default(), state: Mutex::default(), wake: Condvar::new() }))
    }

    /// À appeler quand la vue vient de changer de taille ; `size` est en pixels.
    pub fn resize(&self, size: [i32; 2], mtm: MainThreadMarker) {
        {
            let _drawing = self.drawing.lock().unwrap();
            self.context.update(mtm);
        }
        self.change(|s| (s.size, s.resized) = (size, true));
    }

    fn change(&self, edit: impl FnOnce(&mut State)) {
        edit(&mut self.state.lock().unwrap());
        self.wake.notify_one();
    }
}

struct Api {
    create: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> c_int,
    set_callback: unsafe extern "C" fn(Handle, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    update: unsafe extern "C" fn(Handle) -> u64,
    render: unsafe extern "C" fn(Handle, *mut Param) -> c_int,
    free: unsafe extern "C" fn(Handle),
}

/// Thread de rendu. À fermer avant mpv, et mpv avant sa bibliothèque.
pub struct Renderer {
    surface: Arc<Surface>,
    thread: Option<JoinHandle<()>>,
}

struct Job {
    api: Api,
    mpv: Handle,
    surface: Arc<Surface>,
}

// SAFETY : libmpv accepte d'être appelée depuis n'importe quel thread.
unsafe impl Send for Job {}

impl Renderer {
    /// `mpv` doit être initialisé, avec `vo=libmpv`.
    pub fn start(lib: &Library, mpv: Handle, surface: Arc<Surface>) -> Result<Self, String> {
        macro_rules! sym {
            ($name:literal) => {
                *unsafe { lib.get($name) }.map_err(|e| format!("Moteur vidéo : {e}"))?
            };
        }
        let api = Api {
            create: sym!(b"mpv_render_context_create\0"),
            set_callback: sym!(b"mpv_render_context_set_update_callback\0"),
            update: sym!(b"mpv_render_context_update\0"),
            render: sym!(b"mpv_render_context_render\0"),
            free: sym!(b"mpv_render_context_free\0"),
        };
        let (job, (tx, rx)) = (Job { api, mpv, surface: surface.clone() }, channel());
        let thread = std::thread::spawn(move || job.run(&tx));
        // Attendre le contexte de rendu : sans lui, mpv lirait le son sans l'image.
        match rx.recv() {
            Ok(code) if code >= 0 => Ok(Self { surface, thread: Some(thread) }),
            _ => Err("La carte graphique n'a pas pu afficher la vidéo.".into()),
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.surface.change(|s| s.quit = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

unsafe extern "C" fn proc_address(_: *mut c_void, name: *const c_char) -> *mut c_void {
    unsafe { libc::dlsym(libc::RTLD_DEFAULT, name) }
}

unsafe extern "C" fn on_update(surface: *mut c_void) {
    let surface = unsafe { &*(surface as *const Surface) };
    surface.change(|s| s.updated = true);
}

impl Job {
    fn run(&self, created: &Sender<c_int>) {
        let surface = &*self.surface;
        surface.context.makeCurrentContext();
        let mut init = InitParams { get_proc_address: proc_address, ctx: std::ptr::null_mut() };
        let mut params = [
            Param { kind: PARAM_API_TYPE, data: const { c"opengl" as *const CStr as *mut c_void } },
            Param { kind: PARAM_INIT, data: (&raw mut init).cast() },
            Param { kind: PARAM_END, data: std::ptr::null_mut() },
        ];
        let mut render: Handle = std::ptr::null_mut();
        let code = unsafe { (self.api.create)(&mut render, self.mpv, params.as_mut_ptr()) };
        let _ = created.send(code);
        if code < 0 {
            return;
        }
        unsafe {
            (self.api.set_callback)(render, Some(on_update), (surface as *const Surface).cast_mut().cast());
            self.draw_until_quit(render);
            (self.api.set_callback)(render, None, std::ptr::null_mut());
            (self.api.free)(render);
        }
        NSOpenGLContext::clearCurrentContext();
    }

    unsafe fn draw_until_quit(&self, render: Handle) {
        let surface = &*self.surface;
        loop {
            let (size, updated, resized) = {
                let idle = |s: &mut State| !(s.updated || s.resized || s.quit);
                let mut state = surface.wake.wait_while(surface.state.lock().unwrap(), idle).unwrap();
                if state.quit {
                    return;
                }
                (state.size, std::mem::take(&mut state.updated), std::mem::take(&mut state.resized))
            };
            let has_frame = updated && unsafe { (self.api.update)(render) } & UPDATE_FRAME != 0;
            if (has_frame || resized) && size.iter().all(|&side| side > 0) {
                // Hors du thread principal, personne d'autre ne libère les objets temporaires d'AppKit.
                autoreleasepool(|_| unsafe { self.draw(render, size) });
            }
        }
    }

    unsafe fn draw(&self, render: Handle, [w, h]: [i32; 2]) {
        let mut target = Framebuffer { fbo: 0, w, h, format: 0 };
        let (mut flip, mut block) = (1 as c_int, 0 as c_int);
        let mut params = [
            Param { kind: PARAM_FRAMEBUFFER, data: (&raw mut target).cast() },
            Param { kind: PARAM_FLIP_Y, data: (&raw mut flip).cast() },
            Param { kind: PARAM_BLOCK, data: (&raw mut block).cast() },
            Param { kind: PARAM_END, data: std::ptr::null_mut() },
        ];
        let _drawing = self.surface.drawing.lock().unwrap();
        unsafe { (self.api.render)(render, params.as_mut_ptr()) };
        self.surface.context.flushBuffer();
    }
}
