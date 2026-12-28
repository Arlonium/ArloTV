//! Surface vidéo sous macOS, où mpv dessine avec OpenGL (voir `gl`).
//!
//! Deux vues emboîtées : `clip` définit la partie visible et reçoit la souris, `inner` a la taille
//! de l'image. En plein écran, réduire `clip` seul découvre la barre de commandes sans que
//! l'image change de taille.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSColor, NSColorSpace, NSCursor, NSEvent, NSEventPhase,
    NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSActivityOptions, NSPoint, NSProcessInfo, NSRect, NSSize, NSString};
use raw_window_handle::RawWindowHandle;

use super::gl::Surface;
use super::{CTX, DRAG_WINDOW, HIDE_CURSOR, Input, WATCH_MOVES, push};

/// Vue principale de la fenêtre.
pub type Window = Retained<NSView>;
/// Surface où mpv dessine.
pub type Target = Option<Arc<Surface>>;

/// Réglages de mpv propres à macOS.
pub const MPV_OPTIONS: &[(&str, &str)] = &[
    ("vo", "libmpv"),
    ("hwdec", "videotoolbox,auto-safe"),
    // L'image est demandée à l'heure où elle doit s'afficher : `gl` n'attend pas.
    ("video-timing-offset", "0"),
    // Certificats fournis par macOS : le TLS embarqué ne connaît pas ceux du trousseau.
    ("tls-verify", "yes"),
    ("tls-ca-file", "/etc/ssl/cert.pem"),
];

/// Défilement d'un pavé tactile qui vaut un cran de molette, en points.
const POINTS_PER_STEP: f64 = 40.0;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ArloTVVideo"]
    struct VideoView;

    impl VideoView {
        /// Origine en haut à gauche, comme l'interface.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Les clics sur l'image sont pour nous, pas pour `inner` qui la contient.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.map(|_| self.retain().into_super())
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if event.clickCount() == 2 {
                push(Input::DoubleClick);
            } else if DRAG_WINDOW.load(Relaxed) {
                if let Some(window) = self.window() {
                    window.performWindowDragWithEvent(event);
                }
            } else {
                push(Input::Click);
            }
        }

        // Sans ces deux méthodes, l'interface recevrait la suite d'un clic qu'elle n'a pas vu.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {}

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {}

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _event: &NSEvent) {
            if WATCH_MOVES.load(Relaxed) {
                push(Input::Move);
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            // L'élan d'un pavé tactile dure après le geste : le volume dépasserait.
            if event.momentumPhase() != NSEventPhase::None {
                return;
            }
            // Doigts ou molette vers le haut : plus fort, quel que soit le sens de défilement choisi.
            let up = if event.isDirectionInvertedFromDevice() { -event.scrollingDeltaY() } else { event.scrollingDeltaY() };
            let steps = if event.hasPreciseScrollingDeltas() { up / POINTS_PER_STEP } else { up.clamp(-1.0, 1.0) };
            if steps != 0.0 {
                push(Input::Wheel(steps as f32));
            }
        }
    }
);

impl VideoView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let options = NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(&this), None)
        };
        this.addTrackingArea(&area);
        this
    }
}

pub fn window(handle: RawWindowHandle) -> Option<Window> {
    let RawWindowHandle::AppKit(handle) = handle else { return None };
    // SAFETY : winit donne sa vue, vivante, et eframe nous appelle depuis le thread principal.
    unsafe { Retained::retain(handle.ns_view.as_ptr().cast()) }
}

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("la fenêtre appartient au thread principal")
}

pub struct Host {
    parent: Window,
    clip: Retained<VideoView>,
    inner: Retained<NSView>,
    surface: Target,
    last: Option<([i32; 4], i32)>,
    scale: f64,
    /// Taille donnée à `surface`, en pixels.
    drawn: [i32; 2],
    /// Demande faite à macOS de ne pas mettre l'écran en veille.
    awake: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Host {
    pub fn new(parent: Window, ctx: &egui::Context) -> Self {
        let _ = CTX.set(ctx.clone());
        let mtm = main_thread();
        let clip = VideoView::new(mtm);
        clip.setHidden(true);
        clip.setWantsLayer(true);
        clip.setClipsToBounds(true);
        let inner = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        inner.setWantsLayer(true);
        #[allow(deprecated)] // comme tout OpenGL chez Apple ; sans remplaçant pour OpenGL
        inner.setWantsBestResolutionOpenGLSurface(true);
        clip.addSubview(&inner);
        parent.addSubview_positioned_relativeTo(&clip, NSWindowOrderingMode::Above, None);
        let surface = Surface::new(&inner, mtm);
        Self { parent, clip, inner, surface, last: None, scale: 0.0, drawn: [0; 2], awake: None }
    }

    pub fn target(&self) -> Target {
        self.surface.clone()
    }

    fn scale(&self) -> f64 {
        self.parent.window().map_or(1.0, |w| w.backingScaleFactor())
    }

    /// Place l'image dans `rect` (en pixels) en masquant `hidden_bottom` pixels en bas.
    /// `None` masque la vidéo.
    pub fn place(&mut self, rect: Option<[i32; 4]>, hidden_bottom: i32) {
        let (wanted, scale) = (rect.map(|r| (r, hidden_bottom)), self.scale());
        if wanted == self.last && scale == self.scale {
            return;
        }
        if let Some(([x, y, w, h], cut)) = wanted {
            let area = |x: i32, y: i32, w: i32, h: i32| {
                let [x, y, w, h] = [x, y, w, h].map(|v| f64::from(v) / scale);
                NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
            };
            self.clip.setFrame(area(x, y, w, (h - cut).max(1)));
            self.inner.setFrame(area(0, 0, w, h));
            if self.drawn != [w, h] {
                self.drawn = [w, h];
                if let Some(surface) = &self.surface {
                    surface.resize([w, h], main_thread());
                }
            }
        }
        self.clip.setHidden(wanted.is_none());
        (self.last, self.scale) = (wanted, scale);
    }

    /// Garde l'écran allumé pendant la lecture.
    pub fn keep_awake(&mut self, playing: bool) {
        if playing == self.awake.is_some() {
            return;
        }
        let info = NSProcessInfo::processInfo();
        if let Some(activity) = self.awake.take() {
            // SAFETY : `activity` vient de `beginActivity`, et n'est rendue qu'une fois.
            unsafe { info.endActivity(&activity) };
        } else {
            let options = NSActivityOptions::IdleDisplaySleepDisabled | NSActivityOptions::UserInitiated;
            self.awake = Some(info.beginActivityWithOptions_reason(options, &NSString::from_str("Lecture d'une vidéo")));
        }
    }

    /// Vrai tant que la fenêtre a son propre espace, animation de sortie comprise : d'ici là,
    /// macOS ignore les changements de taille et de position.
    pub fn in_fullscreen_space(&self) -> bool {
        self.parent.window().is_some_and(|w| w.styleMask().contains(NSWindowStyleMask::FullScreen))
    }

    /// Zone de travail de l'écran de la fenêtre, en pixels : [gauche, haut, droite, bas].
    pub fn work_area(&self) -> [i32; 4] {
        let screens = NSScreen::screens(main_thread());
        let (Some(main), Some(screen)) = (screens.firstObject(), self.parent.window().and_then(|w| w.screen())) else {
            return [0, 0, 1280, 800];
        };
        // macOS compte depuis le bas du premier écran, winit depuis le haut.
        let (area, height, scale) = (screen.visibleFrame(), main.frame().size.height, self.scale());
        let top = height - area.origin.y - area.size.height;
        [area.origin.x, top, area.origin.x + area.size.width, top + area.size.height].map(|v| (v * scale).round() as i32)
    }
}

/// macOS montre de lui-même le curseur dès que la souris bouge.
pub fn hide_cursor(hidden: bool) {
    if HIDE_CURSOR.swap(hidden, Relaxed) != hidden {
        NSCursor::setHiddenUntilMouseMoves(hidden);
    }
}

/// Barre de titre aux couleurs de l'app.
pub fn style_title_bar(view: &Window, rgb: [u8; 3]) {
    let Some(window) = view.window() else { return };
    let [r, g, b] = rgb.map(|v| f64::from(v) / 255.0);
    window.setTitlebarAppearsTransparent(true);
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)));
    window.setAppearance(NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }).as_deref());
    // L'interface et la vidéo sont en sRGB : sans cela, un écran P3 les sature.
    window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
}
