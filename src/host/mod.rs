//! La vidéo dans la fenêtre : mpv y affiche ses images lui-même, l'interface n'est jamais
//! redessinée au rythme de la vidéo. Chaque système a sa version de `Host` et des réglages
//! de fenêtre ; ce que la souris fait sur l'image est commun.

use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

#[cfg(target_os = "macos")]
mod gl;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
pub use gl::Renderer;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    Click,
    DoubleClick,
    Move,
    Wheel(f32),
}

static INPUTS: Mutex<Vec<Input>> = Mutex::new(Vec::new());
static CTX: OnceLock<egui::Context> = OnceLock::new();
/// Vrai quand la fenêtre se déplace en tirant l'image (mini-fenêtre).
pub static DRAG_WINDOW: AtomicBool = AtomicBool::new(false);
static HIDE_CURSOR: AtomicBool = AtomicBool::new(false);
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
