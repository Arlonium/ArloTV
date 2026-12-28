//! ArloTV : lecteur IPTV léger pour Windows et macOS (Xtream Codes et M3U).
#![windows_subsystem = "windows"]

mod app;
mod host;
mod images;
mod mpv;
mod source;
mod store;
mod sys;
mod ui;
mod update;

use eframe::egui;
use raw_window_handle::HasWindowHandle;

pub const MIN_SIZE: egui::Vec2 = egui::vec2(820.0, 520.0);

struct Shell(app::App);

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Une playlist déposée sur la fenêtre remplit le formulaire M3U.
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned())) {
            self.0.go(app::View::Connect);
            self.0.form.adding = true;
            self.0.form.m3u = true;
            self.0.form.url = path.display().to_string();
        }
        self.0.images.begin_frame();
        self.0.tick();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.0.shutdown();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::BG.to_normalized_gamma_f32()
    }
}

#[cfg(windows)]
fn icon() -> egui::IconData {
    let icon = image::load_from_memory(include_bytes!("../assets/icon64.png")).expect("icône").into_rgba8();
    egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() }
}

/// Icône vide : macOS garde celle de `ArloTV.app`, nette dans le Dock.
#[cfg(target_os = "macos")]
fn icon() -> egui::IconData {
    egui::IconData::default()
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ArloTV")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size(MIN_SIZE)
            .with_icon(icon()),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "ArloTV",
        options,
        Box::new(|cc| {
            let window = host::window(cc.window_handle()?.as_raw()).ok_or("fenêtre inconnue")?;
            host::style_title_bar(&window, [ui::BG.r(), ui::BG.g(), ui::BG.b()]);
            ui::setup(&cc.egui_ctx);
            Ok(Box::new(Shell(app::App::new(&cc.egui_ctx, window))))
        }),
    )
}
