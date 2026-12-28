//! Liaison minimale avec libmpv. La bibliothèque est embarquée (compressée) dans l'exe et déposée
//! une seule fois dans le dossier de cache local.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::PathBuf;

use libloading::Library;

use crate::host;

#[cfg(windows)]
static LIB: &[u8] = include_bytes!("../vendor/libmpv-2.dll.zst");
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
static LIB: &[u8] = include_bytes!("../vendor/libmpv-arm64.dylib.zst");
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
static LIB: &[u8] = include_bytes!("../vendor/libmpv-x86_64.dylib.zst");
/// À changer en même temps que le fichier de `vendor`.
#[cfg(windows)]
const LIB_TAG: &str = "20261226";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const LIB_TAG: &str = "20261214-arm64";
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const LIB_TAG: &str = "20261214-x86_64";

type Handle = *mut c_void;

#[repr(C)]
struct RawEvent {
    id: c_int,
    error: c_int,
    userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct RawProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct RawEndFile {
    reason: c_int,
    error: c_int,
}

const FORMAT_STRING: c_int = 1;
const EVENT_NONE: c_int = 0;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const EVENT_FILE_LOADED: c_int = 8;
const EVENT_PROPERTY: c_int = 22;
const EVENT_REPLY: c_int = 3;

#[derive(Debug)]
pub enum Event {
    Loaded,
    /// Fin naturelle (`None`) ou erreur de lecture (`Some(message)`).
    Ended(Option<String>),
    /// Propriété observée ou demandée ; `None` quand elle n'a pas de valeur.
    Property(String, Option<String>),
}

pub struct Mpv {
    handle: Handle,
    set_option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    set_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int, *mut c_void) -> c_int,
    command: unsafe extern "C" fn(Handle, u64, *const *const c_char) -> c_int,
    get_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    observe: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    wait_event: unsafe extern "C" fn(Handle, f64) -> *mut RawEvent,
    set_wakeup: unsafe extern "C" fn(Handle, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    destroy: unsafe extern "C" fn(Handle),
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    wake: *mut Box<dyn Fn() + Send + Sync>,
    #[cfg(target_os = "macos")]
    renderer: Option<host::Renderer>,
    _lib: Library,
}

// libmpv autorise l'appel de son API depuis n'importe quel thread ; `wake` n'est que lu.
unsafe impl Send for Mpv {}

unsafe extern "C" fn on_wakeup(data: *mut c_void) {
    unsafe { (*(data as *const Box<dyn Fn() + Send + Sync>))() }
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn lib_path() -> Result<PathBuf, String> {
    let dir = crate::store::cache_dir();
    let path = dir.join(format!("libmpv-{LIB_TAG}.{}", std::env::consts::DLL_EXTENSION));
    let size = zstd::zstd_safe::get_frame_content_size(LIB).ok().flatten().unwrap_or(0);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == size) {
        return Ok(path);
    }
    let bytes = zstd::decode_all(LIB).map_err(|e| format!("Moteur vidéo illisible : {e}"))?;
    // Écriture à côté puis renommage : jamais de bibliothèque à moitié écrite.
    let tmp = dir.join(format!("libmpv-{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| {
        format!("Impossible d'installer le moteur vidéo dans {} : {e}", dir.display())
    })?;
    Ok(path)
}

impl Mpv {
    /// Crée un lecteur qui dessine dans `target`. Lent (chargement de la bibliothèque) :
    /// à appeler hors du thread de l'interface.
    pub fn new(
        target: host::Target,
        options: &[(&str, &str)],
        observed: &[&str],
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let path = lib_path()?;
        unsafe {
            let lib = Library::new(&path).map_err(|e| format!("Moteur vidéo : {e}"))?;
            macro_rules! sym {
                ($name:literal) => {
                    *lib.get($name).map_err(|e| format!("Moteur vidéo : {e}"))?
                };
            }
            let create: unsafe extern "C" fn() -> Handle = sym!(b"mpv_create\0");
            let initialize: unsafe extern "C" fn(Handle) -> c_int = sym!(b"mpv_initialize\0");
            let handle = create();
            if handle.is_null() {
                return Err("Le moteur vidéo n'a pas pu démarrer.".into());
            }
            #[cfg_attr(windows, allow(unused_mut))]
            let mut mpv = Mpv {
                handle,
                set_option: sym!(b"mpv_set_option_string\0"),
                set_property: sym!(b"mpv_set_property_async\0"),
                command: sym!(b"mpv_command_async\0"),
                get_property: sym!(b"mpv_get_property_async\0"),
                observe: sym!(b"mpv_observe_property\0"),
                wait_event: sym!(b"mpv_wait_event\0"),
                set_wakeup: sym!(b"mpv_set_wakeup_callback\0"),
                destroy: sym!(b"mpv_terminate_destroy\0"),
                error_string: sym!(b"mpv_error_string\0"),
                wake: Box::into_raw(Box::new(wake)),
                #[cfg(target_os = "macos")]
                renderer: None,
                _lib: lib,
            };
            #[cfg(windows)]
            (mpv.set_option)(handle, cstr("wid").as_ptr(), cstr(&target.to_string()).as_ptr());
            for (name, value) in options.iter().chain(host::MPV_OPTIONS) {
                let code = (mpv.set_option)(handle, cstr(name).as_ptr(), cstr(value).as_ptr());
                debug_assert!(code >= 0, "option mpv {name}={value} : {}", mpv.error(code));
            }
            let code = initialize(handle);
            if code < 0 {
                return Err(format!("Moteur vidéo : {}", mpv.error(code)));
            }
            #[cfg(target_os = "macos")]
            {
                let surface = target.ok_or("La carte graphique n'a pas pu afficher la vidéo.")?;
                mpv.renderer = Some(host::Renderer::start(&mpv._lib, handle, surface)?);
            }
            for name in observed {
                (mpv.observe)(handle, 0, cstr(name).as_ptr(), FORMAT_STRING);
            }
            (mpv.set_wakeup)(handle, Some(on_wakeup), mpv.wake as *mut c_void);
            Ok(mpv)
        }
    }

    fn error(&self, code: c_int) -> String {
        unsafe { CStr::from_ptr((self.error_string)(code)).to_string_lossy().into_owned() }
    }

    pub fn command(&self, args: &[&str]) {
        let args: Vec<CString> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        unsafe { (self.command)(self.handle, 0, ptrs.as_ptr()) };
    }

    pub fn set(&self, name: &str, value: &str) {
        let (name, value) = (cstr(name), cstr(value));
        let mut ptr = value.as_ptr();
        unsafe {
            (self.set_property)(self.handle, 0, name.as_ptr(), FORMAT_STRING, &raw mut ptr as *mut c_void)
        };
    }

    /// Demande une propriété ; la réponse arrive par `poll`.
    pub fn ask(&self, name: &str) {
        unsafe { (self.get_property)(self.handle, 0, cstr(name).as_ptr(), FORMAT_STRING) };
    }

    /// Prochain évènement en attente, sans bloquer.
    pub fn poll(&self) -> Option<Event> {
        loop {
            unsafe {
                let event = &*(self.wait_event)(self.handle, 0.0);
                match event.id {
                    EVENT_NONE | EVENT_SHUTDOWN => return None,
                    EVENT_FILE_LOADED => return Some(Event::Loaded),
                    EVENT_END_FILE => {
                        let end = &*(event.data as *const RawEndFile);
                        match end.reason {
                            0 => return Some(Event::Ended(None)),
                            4 => return Some(Event::Ended(Some(self.error(end.error)))),
                            _ => {} // arrêt demandé, remplacement ou redirection
                        }
                    }
                    // Une demande refusée (valeur pas encore connue) arrive avec une erreur.
                    EVENT_REPLY if event.error < 0 => {}
                    EVENT_PROPERTY | EVENT_REPLY => {
                        let prop = &*(event.data as *const RawProperty);
                        let name = CStr::from_ptr(prop.name).to_string_lossy().into_owned();
                        let value = (prop.format == FORMAT_STRING && !prop.data.is_null()).then(|| {
                            CStr::from_ptr(*(prop.data as *const *const c_char)).to_string_lossy().into_owned()
                        });
                        return Some(Event::Property(name, value));
                    }
                    _ => {}
                }
            }
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        drop(self.renderer.take());
        unsafe {
            (self.set_wakeup)(self.handle, None, std::ptr::null_mut());
            (self.destroy)(self.handle);
            drop(Box::from_raw(self.wake));
        }
    }
}
