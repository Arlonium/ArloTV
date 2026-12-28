//! Interface : thème, éléments communs et écrans (Direct, Films, Séries, Playlists).

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, CornerRadius, FontFamily, FontId, Frame, Galley, Id, Layout, Margin, Painter,
    Pos2, Rect, Response, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, text::LayoutJob, vec2,
};

use crate::app::{App, Cat, Filter, Mode, Shelf, View};
use crate::source::{self, Details, Episode, Title, clock};
use crate::store::Source;
use crate::update::{self, Update};

pub const BG: Color32 = Color32::from_rgb(0x0d, 0x0d, 0x0e);
const PANEL: Color32 = Color32::from_rgb(0x15, 0x15, 0x16);
const POPUP: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x21);
const RAISED: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2c);
const LINE: Color32 = Color32::from_rgb(0x38, 0x38, 0x3b);
const LINE_STRONG: Color32 = Color32::from_rgb(0x4a, 0x4a, 0x4d);
const TEXT: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf4);
const MUTED: Color32 = Color32::from_rgb(0xb4, 0xb4, 0xb2);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0x6a, 0x4d);

const LIST_W: f32 = 360.0;
const CARD_W: f32 = 420.0;
const BAR_H: f32 = 80.0;
const TRACKS_H: f32 = 168.0;
const ROW_H: f32 = 56.0;

pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let faces: [(&str, &'static [u8]); 2] =
        [("geist", include_bytes!("../assets/Geist-Regular.ttf")), ("geist-sb", include_bytes!("../assets/Geist-SemiBold.ttf"))];
    for (name, bytes) in faces {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let family = |first: &str| std::iter::once(first.to_owned()).chain(fallback.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Name("sb".into()), family("geist-sb"));
    fonts.families.insert(FontFamily::Proportional, family("geist"));
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.animation_time = 0.0; // aucune animation : pas d'images redessinées pour rien
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.scroll = egui::style::ScrollStyle { bar_width: 6.0, ..egui::style::ScrollStyle::floating() };
        s.text_styles.insert(egui::TextStyle::Body, regular(15.0));
        s.text_styles.insert(egui::TextStyle::Button, regular(15.0));
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = BG;
        v.extreme_bg_color = BG;
        v.window_fill = POPUP;
        v.window_stroke = Stroke::new(1.0, LINE_STRONG);
        v.popup_shadow = egui::Shadow::NONE;
        v.window_shadow = egui::Shadow::NONE;
        v.menu_corner_radius = CornerRadius::same(8);
        v.selection.bg_fill = Color32::from_rgb(0x6b, 0x34, 0x28);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        for (w, fill, line) in [
            (&mut v.widgets.inactive, BG, LINE),
            (&mut v.widgets.hovered, RAISED, LINE_STRONG),
            (&mut v.widgets.active, RAISED, LINE_STRONG),
            (&mut v.widgets.open, RAISED, LINE_STRONG),
        ] {
            w.weak_bg_fill = fill;
            w.bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.corner_radius = CornerRadius::same(8);
            w.expansion = 0.0;
        }
    });
}

fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("sb".into()))
}

// ---------------------------------------------------------------- éléments communs

/// Texte coupé par « … » au bout de `rows` lignes.
fn layout(p: &Painter, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    p.layout_job(job)
}

/// Écrit une ligne et renvoie sa hauteur.
fn line(p: &Painter, at: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let galley = layout(p, text, font, color, width, 1);
    let h = galley.size().y;
    p.galley(at, galley, color);
    h
}

fn paragraph(ui: &mut Ui, text: &str, font: FontId, color: Color32, rows: usize) {
    if !text.is_empty() {
        let galley = layout(ui.painter(), text, font, color, ui.available_width(), rows);
        let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
        ui.painter().galley(rect.min, galley, color);
    }
}

fn region<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(ui)
    })
    .inner
}

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    List,
    Back,
    Prev,
    Next,
    Play,
    Pause,
    Minus10,
    Plus10,
    Sound,
    Muted,
    Tracks,
    Mini,
    Full,
    Fill,
    Star,
    StarOn,
    Close,
    Playlists,
    Refresh,
    Trash,
}

/// Icônes tracées sur une grille de 20 × 20, comme dans la maquette.
fn paint_icon(p: &Painter, center: Pos2, icon: Icon, color: Color32) {
    let at = |x: f32, y: f32| center + vec2(x - 10.0, y - 10.0);
    let stroke = Stroke::new(1.6, color);
    let path = |points: &[(f32, f32)]| {
        p.line(points.iter().map(|(x, y)| at(*x, *y)).collect(), stroke);
    };
    let fill = |points: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(points.iter().map(|(x, y)| at(*x, *y)).collect(), color, Stroke::NONE));
    };
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| {
        let pts = (0..=16).map(|i| (from + (to - from) * i as f32 / 16.0).to_radians());
        p.line(pts.map(|a| at(cx + r * a.cos(), cy + r * a.sin())).collect(), stroke);
    };
    match icon {
        Icon::List => [((3.0, 5.0), (17.0, 5.0)), ((3.0, 10.0), (17.0, 10.0)), ((3.0, 15.0), (12.0, 15.0))]
            .iter()
            .for_each(|(a, b)| path(&[*a, *b])),
        Icon::Back => path(&[(12.5, 3.5), (6.0, 10.0), (12.5, 16.5)]),
        Icon::Prev => {
            fill(&[(15.0, 4.0), (15.0, 16.0), (6.0, 10.0)]);
            fill(&[(4.0, 4.0), (6.0, 4.0), (6.0, 16.0), (4.0, 16.0)]);
        }
        Icon::Next => {
            fill(&[(5.0, 4.0), (14.0, 10.0), (5.0, 16.0)]);
            fill(&[(14.0, 4.0), (16.0, 4.0), (16.0, 16.0), (14.0, 16.0)]);
        }
        Icon::Play => fill(&[(6.0, 3.5), (16.0, 10.0), (6.0, 16.5)]),
        Icon::Pause => {
            fill(&[(5.0, 4.0), (8.5, 4.0), (8.5, 16.0), (5.0, 16.0)]);
            fill(&[(11.5, 4.0), (15.0, 4.0), (15.0, 16.0), (11.5, 16.0)]);
        }
        Icon::Minus10 | Icon::Plus10 => {
            let back = icon == Icon::Minus10;
            if back { arc(10.0, 10.5, 7.5, -90.0, -330.0) } else { arc(10.0, 10.5, 7.5, -90.0, 150.0) }
            let s = if back { 1.0 } else { -1.0 };
            fill(&[(10.0, 0.0), (10.0, 6.0), (10.0 - 4.5 * s, 3.0)]);
            p.text(at(10.0, 10.8), Align2::CENTER_CENTER, "10", semibold(8.5), color);
        }
        Icon::Sound | Icon::Muted => {
            path(&[(3.0, 8.0), (3.0, 12.0), (6.0, 12.0), (10.0, 15.0), (10.0, 5.0), (6.0, 8.0), (3.0, 8.0)]);
            if icon == Icon::Muted {
                path(&[(13.0, 8.0), (17.0, 12.0)]);
                path(&[(17.0, 8.0), (13.0, 12.0)]);
            } else {
                arc(11.5, 10.0, 3.0, -50.0, 50.0);
                arc(11.5, 10.0, 6.0, -50.0, 50.0);
            }
        }
        Icon::Tracks => {
            path(&[(2.5, 4.5), (17.5, 4.5), (17.5, 15.5), (2.5, 15.5), (2.5, 4.5)]);
            path(&[(5.0, 9.0), (9.0, 9.0)]);
            path(&[(11.0, 9.0), (15.0, 9.0)]);
            path(&[(5.0, 12.0), (12.0, 12.0)]);
        }
        Icon::Mini => {
            path(&[(17.5, 9.0), (17.5, 4.5), (2.5, 4.5), (2.5, 15.5), (8.0, 15.5)]);
            path(&[(11.0, 11.5), (17.5, 11.5), (17.5, 15.5), (11.0, 15.5), (11.0, 11.5)]);
        }
        Icon::Full => [
            [(3.0, 7.0), (3.0, 3.0), (7.0, 3.0)],
            [(13.0, 3.0), (17.0, 3.0), (17.0, 7.0)],
            [(17.0, 13.0), (17.0, 17.0), (13.0, 17.0)],
            [(7.0, 17.0), (3.0, 17.0), (3.0, 13.0)],
        ]
        .iter()
        .for_each(|c| path(c)),
        Icon::Fill => {
            path(&[(2.5, 3.5), (17.5, 3.5), (17.5, 16.5), (2.5, 16.5), (2.5, 3.5)]);
            path(&[(10.0, 7.0), (10.0, 13.0)]);
            path(&[(7.8, 8.6), (10.0, 6.4), (12.2, 8.6)]);
            path(&[(7.8, 11.4), (10.0, 13.6), (12.2, 11.4)]);
        }
        Icon::Star | Icon::StarOn => {
            let pts: Vec<(f32, f32)> = (0..=10)
                .map(|i| {
                    let (a, r) = ((i as f32 * 36.0 - 90.0).to_radians(), if i % 2 == 0 { 8.0 } else { 3.5 });
                    (10.0 + r * a.cos(), 10.5 + r * a.sin())
                })
                .collect();
            if icon == Icon::StarOn {
                for i in (0..10).step_by(2) {
                    fill(&[pts[i], pts[i + 1], (10.0, 10.5), pts[(i + 9) % 10]]);
                }
            }
            path(&pts);
        }
        Icon::Close => {
            path(&[(4.5, 4.5), (15.5, 15.5)]);
            path(&[(15.5, 4.5), (4.5, 15.5)]);
        }
        Icon::Playlists => {
            for y in [4.0, 10.0] {
                path(&[(3.0, y), (17.0, y)]);
            }
            path(&[(3.0, 16.0), (10.0, 16.0)]);
            path(&[(15.0, 13.0), (15.0, 19.0)]);
            path(&[(12.0, 16.0), (18.0, 16.0)]);
        }
        Icon::Refresh => {
            arc(10.0, 10.0, 6.5, -40.0, 270.0);
            fill(&[(10.0, 0.5), (10.0, 6.5), (14.5, 3.5)]);
        }
        Icon::Trash => {
            path(&[(3.0, 5.0), (17.0, 5.0)]);
            path(&[(8.0, 5.0), (8.0, 2.5), (12.0, 2.5), (12.0, 5.0)]);
            path(&[(5.0, 5.0), (6.0, 17.5), (14.0, 17.5), (15.0, 5.0)]);
        }
    }
}

fn focus_ring(ui: &Ui, response: &Response, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect, radius, Stroke::new(2.0, ACCENT), StrokeKind::Inside);
    }
}

fn icon_at(ui: &mut Ui, rect: Rect, icon: Icon, label: &str, fill: Option<Color32>, color: Color32) -> bool {
    let response = icon_response(ui, rect, icon, label, fill, color);
    // Aligné à droite de l'icône : vers la gauche, l'infobulle ne passe jamais sous la vidéo.
    let mut tip = egui::Tooltip::for_enabled(&response);
    tip.popup = tip.popup.align(egui::RectAlign::BOTTOM_END);
    tip.show(|ui| ui.label(label));
    response.clicked()
}

/// Bouton de la barre du lecteur. La vidéo est une fenêtre à part, qui couvre tout ce qui dépasse
/// sur elle : le nom s'écrit donc dans la barre, sous l'icône.
fn bar_icon(ui: &mut Ui, bar: Rect, rect: Rect, icon: Icon, label: &str, fill: Option<Color32>, color: Color32) -> bool {
    let response = icon_response(ui, rect, icon, label, fill, color);
    if response.hovered() || response.has_focus() {
        let name = ui.painter().layout_no_wrap(label.to_owned(), regular(12.0), TEXT);
        let half = name.size().x / 2.0;
        let x = rect.center().x.min(bar.right() - half).max(bar.left() + half);
        ui.painter().galley(pos2(x - half, bar.bottom() - name.size().y - 1.0), name, TEXT);
    }
    response.clicked()
}

fn icon_response(ui: &mut Ui, rect: Rect, icon: Icon, label: &str, fill: Option<Color32>, color: Color32) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(("icone", label)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let fill = if response.hovered() && fill.is_none() { Some(RAISED) } else { fill };
    let radius = if rect.width() >= 48.0 { rect.width() / 2.0 } else { 8.0 };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, radius, fill);
    }
    paint_icon(ui.painter(), rect.center(), icon, color);
    focus_ring(ui, &response, radius);
    response
}

fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> bool {
    let (_, rect) = ui.allocate_space(vec2(44.0, 44.0));
    icon_at(ui, rect, icon, label, None, TEXT)
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Solid,
    Outline,
    Quiet,
}

fn button(ui: &mut Ui, text: &str, size: Vec2, look: Look) -> bool {
    let font = if look == Look::Solid { semibold(15.0) } else { regular(15.0) };
    let color = if look == Look::Solid { BG } else { TEXT };
    let mut size = size;
    if size.x <= 0.0 {
        size.x = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), color).size().x + 36.0;
    }
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let hot = response.hovered();
    match look {
        Look::Solid => {
            ui.painter().rect_filled(rect, 8.0, if hot { Color32::WHITE } else { TEXT });
        }
        Look::Outline | Look::Quiet => {
            if hot {
                ui.painter().rect_filled(rect, 8.0, RAISED);
            }
            if look == Look::Outline {
                ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, LINE_STRONG), StrokeKind::Inside);
            }
        }
    }
    let galley = layout(ui.painter(), text, font, color, rect.width() - 16.0, 1);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    focus_ring(ui, &response, 8.0);
    response.clicked()
}

fn tab(ui: &mut Ui, text: &str, width: f32, on: bool, fill: Color32, on_color: Color32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text));
    if on || response.hovered() {
        ui.painter().rect_filled(rect, 8.0, if on { fill } else { RAISED.gamma_multiply(0.5) });
    }
    let (font, color) = if on { (semibold(15.0), on_color) } else { (regular(15.0), MUTED) };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    focus_ring(ui, &response, 8.0);
    response.clicked()
}

/// Ligne d'une liste de choix : la ligne active est inversée.
fn choice(ui: &mut Ui, text: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, text));
    if !ui.is_rect_visible(rect) {
        return response.clicked();
    }
    if on || response.hovered() {
        ui.painter().rect_filled(rect, 6.0, if on { TEXT } else { RAISED });
    }
    let (font, color) = if on { (semibold(15.0), BG) } else { (regular(15.0), TEXT) };
    let galley = layout(ui.painter(), text, font, color, rect.width() - 24.0, 1);
    ui.painter().galley(pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley, color);
    focus_ring(ui, &response, 6.0);
    response.clicked()
}

fn field(ui: &mut Ui, id: &str, text: &mut String, hint: &str, size: Vec2, password: bool) -> Response {
    let edit = TextEdit::singleline(text)
        .id(Id::unique(id))
        .hint_text(egui::RichText::new(hint).color(Color32::from_rgb(0x8f, 0x8f, 0x8d)))
        .password(password)
        .font(regular(15.0))
        .align(egui::Align2::LEFT_CENTER)
        .min_size(size)
        .desired_width(size.x)
        .frame(Frame::NONE.inner_margin(Margin::symmetric(14, 0)));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(rect, 8.0, BG, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let response = ui.put(rect, edit);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.5, ACCENT), StrokeKind::Inside);
    }
    response
}

fn progress(p: &Painter, rect: Rect, share: f32, track: Color32) {
    p.rect_filled(rect, rect.height() / 2.0, track);
    let share = share.clamp(0.0, 1.0);
    if share > 0.0 {
        let done = Rect::from_min_size(rect.min, vec2((rect.width() * share).max(rect.height()), rect.height()));
        p.rect_filled(done, rect.height() / 2.0, ACCENT);
    }
}

fn duration(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn runtime(secs: u32) -> String {
    match (secs / 3600, secs % 3600 / 60) {
        (0, 0) => String::new(),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

/// 20000 → « 20 000 ».
fn thousands(n: usize) -> String {
    if n < 1000 { n.to_string() } else { format!("{}\u{a0}{:03}", thousands(n / 1000), n % 1000) }
}

/// Découpe pour remplir `rect` sans déformer (équivalent de `object-fit: cover`).
fn cover(tex: &TextureHandle, rect: Rect, focus: Pos2) -> Rect {
    let (t, r) = (tex.resolution_vec2(), rect.size());
    let scale = (r.x / t.x).max(r.y / t.y);
    let shown = vec2(r.x / (t.x * scale), r.y / (t.y * scale));
    Rect::from_min_size(pos2((1.0 - shown.x) * focus.x, (1.0 - shown.y) * focus.y), shown)
}

fn picture(ui: &Ui, tex: &TextureHandle, rect: Rect, radius: u8, focus: Pos2) {
    egui::Image::new((tex.id(), rect.size())).uv(cover(tex, rect, focus)).corner_radius(CornerRadius::same(radius)).paint_at(ui, rect);
}

fn cat_name(cat: Cat, names: &[String], all: &str) -> String {
    match cat {
        Cat::All => all.to_owned(),
        Cat::Favorites => "Favoris".to_owned(),
        Cat::Started => "À reprendre".to_owned(),
        Cat::Index(i) => names.get(i as usize).cloned().unwrap_or_default(),
    }
}

/// Liste des catégories. Vrai si le choix a changé.
fn category(ui: &mut Ui, id: &str, width: f32, filter: &mut Filter, names: &[String], all: &str, extra: &[Cat]) -> bool {
    let before = filter.cat;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 44.0;
        ui.spacing_mut().button_padding = vec2(14.0, 0.0);
        ComboBox::from_id_salt(id)
            .width(width)
            .height(440.0)
            .truncate()
            .selected_text(cat_name(filter.cat, names, all))
            .show_ui(ui, |ui| {
                ui.set_width(width.max(260.0) - 14.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                let indexed = (0..names.len() as u32).map(Cat::Index);
                for cat in std::iter::once(Cat::All).chain(extra.iter().copied()).chain(indexed) {
                    if choice(ui, &cat_name(cat, names, all), filter.cat == cat) {
                        filter.cat = cat;
                        ui.close();
                    }
                }
            });
    });
    filter.stale |= filter.cat != before;
    filter.cat != before
}

// ---------------------------------------------------------------- écrans

enum Act {
    Toggle(u32, f32),
    Play(u32),
    Episode(Box<(Title, Episode)>),
    Favorite(String),
    Season(u32),
    Close,
}

impl App {
    pub fn show(&mut self, ui: &mut Ui) {
        self.refilter();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, BG);
        let mut video = None;
        if self.mode != Mode::Normal || self.watching() {
            video = Some(self.player(ui, full));
        } else {
            match self.view {
                View::Connect => self.connect_view(ui, full),
                View::Live => video = self.live_view(ui, full),
                View::Movies | View::Series => self.shelf_view(ui, full),
            }
        }
        self.place_video(video);
        // Au-dessus de la liste, ou sur une ligne dans la barre : jamais sous la vidéo.
        let bar_only = video.is_some() && !(self.view == View::Live && self.cfg.list_open && self.mode == Mode::Normal);
        let lift = if bar_only { 0.0 } else { self.update_banner(ui, full) };
        if let Some((text, _)) = self.toast.clone() {
            let width = if bar_only { full.width() - 32.0 } else { 328.0 };
            let galley = layout(ui.painter(), &text, regular(14.0), TEXT, width - 28.0, 4);
            let size = vec2(width, galley.size().y + 24.0);
            let rect = Rect::from_min_size(pos2(full.left() + 16.0, full.bottom() - size.y - 16.0 - lift), size);
            ui.painter().rect(rect, 8.0, POPUP, Stroke::new(1.0, LINE_STRONG), StrokeKind::Inside);
            ui.painter().galley(rect.min + vec2(14.0, 12.0), galley, TEXT);
        }
    }

    /// Propose la nouvelle version en bas à gauche, ou à droite du formulaire d'ajout.
    /// Renvoie la hauteur prise à gauche, où s'affichent aussi les messages.
    fn update_banner(&mut self, ui: &Ui, full: Rect) -> f32 {
        let (title, detail, action) = match &self.update {
            Update::None => return 0.0,
            Update::Available(r) => (format!("ArloTV {} est disponible", r.version), format!("Tu utilises la {}.", update::VERSION), Some("Mettre à jour")),
            Update::Downloading(r, percent) => (format!("ArloTV {}", r.version), format!("Téléchargement, {percent} %"), None),
            Update::Ready(r) => (format!("ArloTV {} est prête", r.version), "Redémarre pour l'utiliser.".into(), Some("Redémarrer")),
            Update::Failed(_, e) => ("Mise à jour impossible".into(), e.clone(), Some("Réessayer")),
        };
        let (mut accepted, mut refused) = (false, false);
        let form = self.view == View::Connect;
        let (pivot, corner) = if form { (Align2::RIGHT_BOTTOM, vec2(-16.0, -16.0)) } else { (Align2::LEFT_BOTTOM, vec2(16.0, -16.0)) };
        let area = egui::Area::new(Id::unique("mise-a-jour")).order(egui::Order::Foreground).pivot(pivot);
        let shown = area.fixed_pos(pivot.pos_in_rect(&full) + corner).show(ui.ctx(), |ui| {
            let frame = Frame::NONE.fill(POPUP).stroke(Stroke::new(1.0, LINE_STRONG)).corner_radius(8).inner_margin(Margin::same(15));
            frame.show(ui, |ui| {
                ui.set_width(296.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                paragraph(ui, &title, semibold(15.0), TEXT, 1);
                paragraph(ui, &detail, regular(14.0), MUTED, 4);
                if let Some(action) = action {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        accepted = button(ui, action, vec2(150.0, 40.0), Look::Solid);
                        refused = button(ui, "Plus tard", vec2(110.0, 40.0), Look::Outline);
                    });
                }
            });
        });
        match (&self.update, accepted) {
            (Update::Ready(_), true) => self.restart(),
            (_, true) => self.start_update(),
            _ if refused => self.update = Update::None,
            _ => {}
        }
        if form { 0.0 } else { shown.response.rect.height() + 8.0 }
    }

    fn nav(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (328.0 - 44.0 - 12.0) / 3.0;
            for (view, label) in [(View::Live, "Direct"), (View::Movies, "Films"), (View::Series, "Séries")] {
                if tab(ui, label, width, self.view == view, RAISED, TEXT) {
                    self.go(view);
                }
            }
            if icon_button(ui, Icon::Playlists, "Playlists") {
                self.go(View::Connect);
            }
        });
    }

    // ------------------------------------------------------------ direct

    fn live_view(&mut self, ui: &mut Ui, full: Rect) -> Option<(Rect, f32)> {
        let list = if self.cfg.list_open { LIST_W.min(full.width() * 0.5) } else { 0.0 };
        let (left, right) = full.split_left_right_at_x(full.left() + list);
        if self.cfg.list_open {
            ui.painter().rect_filled(left, 0.0, PANEL);
            region(ui, left.shrink(16.0), |ui| self.channel_list(ui));
        }
        Some(self.player(ui, right))
    }

    fn channel_list(&mut self, ui: &mut Ui) {
        self.nav(ui);
        if self.view != View::Live {
            return;
        }
        ui.add_space(4.0);
        let width = ui.available_width();
        let search = field(ui, "recherche-direct", &mut self.live.query, "Rechercher une chaîne", vec2(width, 44.0), false);
        if std::mem::take(&mut self.focus_search) {
            search.request_focus();
        }
        if search.changed() {
            self.live.stale = true;
            self.scroll_to_channel = true;
        }
        if category(ui, "categorie-direct", width, &mut self.live, &self.catalog.channel_cats, "Toutes les chaînes", &[Cat::Favorites]) {
            self.scroll_to_channel = true;
        }
        self.refilter();
        ui.add_space(4.0);
        if !self.ready {
            let text = self.loading.clone().unwrap_or_else(|| "Aucun catalogue chargé.".into());
            return paragraph(ui, &text, regular(15.0), MUTED, 3);
        }
        if self.live.hits.is_empty() {
            let text = if self.live.cat == Cat::Favorites && self.live.query.is_empty() {
                "Aucun favori pour l'instant. Ajoute une chaîne avec l'étoile, sous la vidéo."
            } else {
                "Aucune chaîne ne correspond. Essaie un autre nom ou « Toutes les chaînes »."
            };
            return paragraph(ui, text, regular(15.0), MUTED, 3);
        }

        let current = self.current_channel();
        let step = ROW_H + 2.0;
        let mut area = ScrollArea::vertical().id_salt("chaines").auto_shrink(false);
        if std::mem::take(&mut self.scroll_to_channel) {
            // Garder la chaîne en vue, avec deux voisines au-dessus ; sinon, repartir du haut.
            let at = current.and_then(|c| self.live.hits.iter().position(|h| *h as usize == c)).unwrap_or(0);
            area = area.vertical_scroll_offset((at as f32 - 2.0).max(0.0) * step);
        }
        ui.spacing_mut().item_spacing.y = 2.0;
        let (mut chosen, mut visible) = (None, Vec::new());
        let count = self.live.hits.len();
        area.show_rows(ui, ROW_H, count, |ui, rows| {
            for row in rows {
                let index = self.live.hits[row] as usize;
                visible.push(index);
                if self.channel_row(ui, index, current == Some(index)) {
                    chosen = Some(index);
                }
            }
        });
        // Pendant le défilement, ne pas demander le guide de chaînes qui ne font que passer.
        if ui.input(|i| i.smooth_scroll_delta().y == 0.0 && !i.pointer.primary_down()) {
            for index in visible {
                self.want_epg(index);
            }
        }
        if let Some(index) = chosen {
            self.play_channel(index);
        }
    }

    fn channel_row(&self, ui: &mut Ui, index: usize, on: bool) -> bool {
        let channel = &self.catalog.channels[index];
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, ROW_H), Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &channel.name));
        let p = ui.painter();
        if on || response.hovered() {
            p.rect_filled(rect, 8.0, if on { TEXT } else { RAISED });
        }
        let (main, soft) = if on { (BG, Color32::from_rgb(0x4a, 0x4a, 0x49)) } else { (TEXT, MUTED) };
        line(p, pos2(rect.left() + 10.0, rect.center().y - 9.0), &channel.num.to_string(), regular(13.0), soft, 36.0);
        let now = source::now();
        let current = self.programs(index).first().filter(|p| p.start <= now);
        let x = rect.left() + 48.0;
        let text_width = rect.right() - x - if current.is_some() { 66.0 } else { 12.0 };
        match current {
            Some(prog) => {
                line(p, pos2(x, rect.top() + 9.0), &channel.name, semibold(15.0), main, text_width);
                line(p, pos2(x, rect.top() + 30.0), &prog.title, regular(13.0), soft, text_width);
                let bar = Rect::from_min_size(pos2(rect.right() - 56.0, rect.center().y - 1.5), vec2(44.0, 3.0));
                let share = (now - prog.start) as f32 / (prog.end - prog.start) as f32;
                progress(p, bar, share, if on { Color32::from_rgb(0xc4, 0xc4, 0xc2) } else { LINE_STRONG });
            }
            None => {
                line(p, pos2(x, rect.center().y - 9.0), &channel.name, semibold(15.0), main, text_width);
            }
        }
        focus_ring(ui, &response, 8.0);
        response.clicked()
    }

    // ------------------------------------------------------------ lecteur

    /// Dessine le lecteur. Renvoie la zone de la vidéo et la hauteur masquée par la barre.
    fn player(&mut self, ui: &mut Ui, area: Rect) -> (Rect, f32) {
        if self.mode == Mode::Mini {
            self.player_message(ui, area);
            return (area, 0.0);
        }
        let tracks = if self.tracks_open { TRACKS_H } else { 0.0 };
        if self.mode == Mode::Fullscreen {
            let cut = if self.bar_visible() { BAR_H + tracks } else { 0.0 };
            let (top, bottom) = area.split_top_bottom_at_y(area.bottom() - cut);
            self.player_message(ui, top);
            if cut > 0.0 {
                self.bar_hovered = ui.rect_contains_pointer(bottom);
                self.controls(ui, bottom);
            }
            return (area, cut);
        }
        let room = area.height() - BAR_H - tracks;
        // En direct, la vidéo prend juste sa hauteur : la place restante va sous la barre, pas en
        // bandes noires. Un film garde toute la fenêtre.
        let widest = if self.cfg.fill { 0.0 } else { self.props.aspect };
        let height = if self.watching() { room } else { (area.width() / widest.max(16.0 / 9.0)).min(room) };
        let video = Rect::from_min_size(area.min, vec2(area.width(), height));
        ui.painter().rect_filled(video, 0.0, Color32::BLACK);
        self.player_message(ui, video);
        let bar = Rect::from_min_size(video.left_bottom(), vec2(area.width(), BAR_H + tracks));
        self.controls(ui, bar);
        let rest = Rect::from_min_max(bar.left_bottom(), area.max);
        if rest.height() >= 130.0 {
            region(ui, rest.shrink2(vec2(28.0, 12.0)), |ui| self.info(ui));
        } else if rest.height() >= 24.0 {
            self.next_line(ui, rest);
        }
        (video, 0.0)
    }

    /// Texte à la place de l'image : ouverture du flux, coupure ou erreur.
    fn player_message(&mut self, ui: &mut Ui, area: Rect) {
        if self.has_picture() {
            return;
        }
        let audio_only = self.playing.as_ref().is_some_and(|p| p.loaded) && self.props.width == 0;
        let (title, detail, retry) = match (&self.mpv_error, &self.playing) {
            (Some(e), _) => (e.clone(), String::new(), false),
            (None, Some(p)) => match &p.error {
                Some(e) => (e.clone(), "Elle est peut-être hors service, ou déjà regardée ailleurs avec ce compte.".into(), true),
                None if audio_only => (p.title.clone(), String::new(), false),
                None if p.retries == 1 => (p.title.clone(), "Reconnexion".into(), false),
                None if p.retries > 1 => (format!("{} ne répond pas", p.title), format!("Nouvel essai, {} sur {}", p.retries, p.max_retries()), false),
                None => (p.title.clone(), "Ouverture du flux".into(), false),
            },
            (None, None) if self.ready && !self.catalog.channels.is_empty() => ("Choisis une chaîne".into(), String::new(), false),
            (None, None) => (self.loading.clone().unwrap_or_default(), String::new(), false),
        };
        let p = ui.painter().with_clip_rect(area);
        let c = area.center();
        let width = (area.width() - 32.0).max(40.0);
        let big = layout(&p, &title, semibold(20.0), TEXT, width, 1);
        p.galley(c - vec2(big.size().x / 2.0, 26.0), big, TEXT);
        let small = layout(&p, &detail, regular(15.0), MUTED, width, 1);
        p.galley(c + vec2(-small.size().x / 2.0, 4.0), small, MUTED);
        if retry && self.mode != Mode::Mini {
            let rect = Rect::from_center_size(c + vec2(0.0, 62.0), vec2(140.0, 44.0));
            if region(ui, rect, |ui| button(ui, "Réessayer", vec2(140.0, 44.0), Look::Outline)) {
                self.retry();
            }
        }
    }

    fn controls(&mut self, ui: &mut Ui, area: Rect) {
        ui.painter().rect_filled(area, 0.0, BG);
        if self.tracks_open {
            let tracks = Rect::from_min_size(area.min, vec2(area.width(), TRACKS_H));
            region(ui, tracks.shrink2(vec2(24.0, 12.0)), |ui| self.track_list(ui));
        }
        let vod = self.watching();
        let bar = Rect::from_min_max(pos2(area.left() + 16.0, area.bottom() - BAR_H), pos2(area.right() - 16.0, area.bottom()));
        let y = bar.center().y;
        let square = |x: f32, s: f32| Rect::from_center_size(pos2(x + s / 2.0, y), vec2(s, s));

        // À gauche : liste ou retour, puis transport.
        let mut x = bar.left();
        if vod {
            if bar_icon(ui, bar, square(x, 44.0), Icon::Back, "Retour", Some(RAISED), TEXT) {
                return self.leave_player();
            }
        } else if self.mode == Mode::Normal {
            let label = if self.cfg.list_open { "Masquer la liste" } else { "Afficher la liste" };
            if bar_icon(ui, bar, square(x, 44.0), Icon::List, label, Some(RAISED), TEXT) {
                self.cfg.list_open = !self.cfg.list_open;
            }
        }
        x += 52.0;
        let (before, after) = if vod { ((Icon::Minus10, "Reculer de 10 secondes"), (Icon::Plus10, "Avancer de 10 secondes")) } else { ((Icon::Prev, "Chaîne précédente"), (Icon::Next, "Chaîne suivante")) };
        if bar_icon(ui, bar, square(x, 44.0), before.0, before.1, None, TEXT) {
            if vod { self.seek_to(self.props.pos - 10.0) } else { self.zap(-1) }
        }
        x += 48.0;
        let stopped = self.props.paused || self.playing.as_ref().is_none_or(|p| p.error.is_some());
        let (icon, label) = if stopped { (Icon::Play, "Lecture") } else { (Icon::Pause, "Pause") };
        if bar_icon(ui, bar, square(x, 48.0), icon, label, Some(TEXT), BG) {
            self.toggle_pause();
        }
        x += 52.0;
        if bar_icon(ui, bar, square(x, 44.0), after.0, after.1, None, TEXT) {
            if vod { self.seek_to(self.props.pos + 10.0) } else { self.zap(1) }
        }
        x += 48.0;
        if vod
            && let Some((series, episode)) = self.next_episode()
        {
            if bar_icon(ui, bar, square(x, 44.0), Icon::Next, "Épisode suivant", None, TEXT) {
                return self.play_episode(&series, &episode);
            }
            x += 48.0;
        }

        // À droite, depuis le bord.
        let mut right = bar.right();
        let mut take = |w: f32| {
            right -= w;
            right
        };
        let full_label = if self.mode == Mode::Fullscreen { "Quitter le plein écran" } else { "Plein écran" };
        if bar_icon(ui, bar, square(take(44.0), 44.0), Icon::Full, full_label, None, TEXT) {
            self.toggle_fullscreen();
        }
        if bar.width() > 480.0 {
            let (label, back) = if self.cfg.fill { ("Image entière", Some(RAISED)) } else { ("Remplir sans bandes noires", None) };
            if bar_icon(ui, bar, square(take(44.0), 44.0), Icon::Fill, label, back, TEXT) {
                self.toggle_fill();
            }
        }
        if bar_icon(ui, bar, square(take(44.0), 44.0), Icon::Mini, "Mini-fenêtre toujours visible", None, TEXT) {
            self.set_mode(Mode::Mini);
        }
        let fill = self.tracks_open.then_some(RAISED);
        if bar_icon(ui, bar, square(take(44.0), 44.0), Icon::Tracks, "Audio et sous-titres", fill, TEXT) {
            self.tracks_open = !self.tracks_open;
        }
        if bar.width() > 604.0 {
            let slider = Rect::from_center_size(pos2(take(84.0) + 38.0, y), vec2(72.0, 44.0));
            let level = if self.cfg.muted { 0.0 } else { self.cfg.volume as f32 / 100.0 };
            if let Some(v) = self.slider(ui, slider, level, "Volume") {
                self.set_volume(v as f64 * 100.0);
            }
        }
        let (icon, label) = if self.cfg.muted { (Icon::Muted, "Rétablir le son") } else { (Icon::Sound, "Couper le son") };
        if bar_icon(ui, bar, square(take(44.0), 44.0), icon, label, None, TEXT) {
            self.toggle_mute();
        }
        if let Some(index) = self.current_channel() {
            let key = format!("c:{}", self.catalog.channels[index].id);
            let on = self.is_favorite(&key);
            let (icon, label) = if on { (Icon::StarOn, "Retirer des favoris") } else { (Icon::Star, "Ajouter aux favoris") };
            if bar_icon(ui, bar, square(take(44.0), 44.0), icon, label, None, if on { ACCENT } else { TEXT }) {
                self.toggle_favorite(&key);
            }
        }

        // Au milieu : titre, horaires et avancement.
        let middle = Rect::from_min_max(pos2(x + 12.0, bar.top()), pos2(right - 14.0, bar.bottom()));
        if middle.width() > 60.0 {
            self.timeline(ui, middle);
        }
    }

    /// Curseur horizontal. Renvoie la nouvelle valeur (0 à 1) quand on clique ou qu'on tire.
    fn slider(&self, ui: &mut Ui, rect: Rect, value: f32, label: &str) -> Option<f32> {
        let response = ui.interact(rect, ui.scope_id().with(label), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::slider(true, value as f64, label));
        let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
        progress(ui.painter(), track, value, LINE);
        if response.hovered() || response.dragged() {
            ui.painter().circle_filled(pos2(track.left() + track.width() * value.clamp(0.0, 1.0), track.center().y), 6.0, TEXT);
        }
        let pressed = response.is_pointer_button_down_on() || response.clicked();
        pressed.then(|| response.interact_pointer_pos()).flatten().map(|p| ((p.x - track.left()) / track.width()).clamp(0.0, 1.0))
    }

    fn timeline(&mut self, ui: &mut Ui, area: Rect) {
        let y = area.center().y;
        let (mut title, mut times, mut share) = (String::new(), String::new(), 0.0);
        let vod = self.watching();
        if let Some(p) = &self.playing {
            title = p.title.clone();
            if p.loaded && self.props.buffering {
                title = format!("{title}, mise en mémoire");
            }
        }
        if vod {
            times = format!("{} / {}", duration(self.props.pos), duration(self.props.dur));
            share = if self.props.dur > 0.0 { (self.props.pos / self.props.dur) as f32 } else { 0.0 };
        } else if let Some(index) = self.current_channel() {
            let now = source::now();
            if let Some(prog) = self.programs(index).first().filter(|p| p.start <= now) {
                times = format!("{} – {}", clock(prog.start), clock(prog.end));
                share = (now - prog.start) as f32 / (prog.end - prog.start) as f32;
                if !self.cfg.list_open || self.mode == Mode::Fullscreen {
                    title = format!("{title}, {}", prog.title);
                }
            }
        }
        if let Some(digits) = self.pending_digits() {
            title = format!("Chaîne {digits}");
        }
        let times_width = if times.is_empty() || area.width() < 220.0 {
            0.0
        } else {
            let r = ui.painter().text(pos2(area.right(), y - 11.0), Align2::RIGHT_CENTER, &times, regular(14.0), MUTED);
            r.width() + 12.0
        };
        line(ui.painter(), pos2(area.left(), y - 21.0), &title, semibold(15.0), TEXT, area.width() - times_width);
        let track = Rect::from_min_size(pos2(area.left(), y + 9.0), vec2(area.width(), 4.0));
        if !vod {
            return progress(ui.painter(), track, share, LINE);
        }
        let hit = track.expand2(vec2(0.0, 14.0));
        if let Some(v) = self.slider(ui, hit, share, "Position")
            && (ui.input(|i| i.pointer.primary_released()) || (v - share).abs() as f64 * self.props.dur > 5.0)
        {
            self.seek_to(v as f64 * self.props.dur);
        }
        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()).filter(|p| hit.contains(*p)) {
            let at = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0) as f64 * self.props.dur;
            let x = pointer.x.clamp(track.left() + 24.0, track.right() - 24.0);
            ui.painter().text(pos2(x, track.bottom() + 6.0), Align2::CENTER_TOP, duration(at), regular(13.0), TEXT);
        }
    }

    fn track_list(&mut self, ui: &mut Ui) {
        let tracks = self.props.tracks.clone();
        let mut chosen = None;
        ui.columns(2, |cols| {
            for (ui, audio, title) in cols.iter_mut().zip([(true, "Audio"), (false, "Sous-titres")]).map(|(ui, (a, t))| (ui, a, t)) {
                ui.label(egui::RichText::new(title).font(semibold(15.0)));
                ScrollArea::vertical().id_salt(title).auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let list: Vec<_> = tracks.iter().filter(|t| t.audio == audio).collect();
                    if !audio && choice(ui, "Aucun", !list.iter().any(|t| t.selected)) {
                        chosen = Some((false, None));
                    }
                    for t in &list {
                        if choice(ui, &t.label, t.selected) {
                            chosen = Some((audio, Some(t.id)));
                        }
                    }
                    if audio && list.is_empty() {
                        paragraph(ui, "Aucune piste audio", regular(15.0), MUTED, 1);
                    }
                });
            }
        });
        if let Some((audio, id)) = chosen {
            self.select_track(audio, id);
        }
    }

    /// Peu de place sous la barre : le programme suivant, sur une ligne.
    fn next_line(&self, ui: &Ui, area: Rect) {
        let Some(index) = self.current_channel() else { return };
        let now = source::now();
        if let Some(next) = self.programs(index).iter().find(|p| p.start > now) {
            let text = format!("Ensuite, à {} : {}", clock(next.start), next.title);
            line(ui.painter(), pos2(area.left() + 24.0, area.center().y - 10.0), &text, regular(15.0), MUTED, area.width() - 48.0);
        }
    }

    /// Sous la vidéo en direct : programme en cours à gauche, suite à droite.
    fn info(&mut self, ui: &mut Ui) {
        let Some(index) = self.current_channel() else { return };
        let now = source::now();
        let programs = self.programs(index);
        let (current, next) = match programs.first() {
            Some(p) if p.start <= now => (Some(p.clone()), programs[1..].iter().take(4).cloned().collect::<Vec<_>>()),
            _ => (None, programs.iter().take(4).cloned().collect()),
        };
        self.want_epg(index);
        let area = ui.available_rect_before_wrap();
        let split = if next.is_empty() { area.right() } else { area.left() + area.width() * 0.6 - 20.0 };
        region(ui, Rect::from_min_max(area.min, pos2(split, area.bottom())), |ui| {
            let title = current.as_ref().map_or(self.catalog.channels[index].name.as_str(), |p| p.title.as_str());
            paragraph(ui, title, semibold(28.0), TEXT, 1);
            if let Some(p) = &current {
                let rows = (((area.height() - 74.0) / 20.0) as usize).clamp(1, 5);
                paragraph(ui, &p.desc, regular(15.0), MUTED, rows);
            }
            let tech = self.tech();
            paragraph(ui, &tech, regular(13.0), MUTED, 1);
        });
        if !next.is_empty() {
            region(ui, Rect::from_min_max(pos2(split + 40.0, area.top() + 6.0), area.max), |ui| {
                paragraph(ui, "Ensuite", semibold(15.0), TEXT, 1);
                for p in next {
                    if ui.available_height() < 20.0 {
                        break;
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                    line(ui.painter(), rect.min, &clock(p.start), regular(15.0), MUTED, 50.0);
                    line(ui.painter(), rect.min + vec2(58.0, 0.0), &p.title, regular(15.0), TEXT, rect.width() - 58.0);
                }
            });
        }
    }

    fn tech(&self) -> String {
        let p = &self.props;
        if p.width == 0 {
            return String::new();
        }
        let mut parts = vec![format!("{} × {}", p.width, p.height)];
        if p.fps > 1.0 {
            parts.push(format!("{} images/s", p.fps.round()));
        }
        parts.push(match p.hwdec.as_str() {
            "" | "no" => "décodage par le processeur".into(),
            _ => "décodage par la carte graphique".into(),
        });
        parts.join(", ")
    }

    // ------------------------------------------------------------ films et séries

    fn shelf_view(&mut self, ui: &mut Ui, full: Rect) {
        let series = self.view == View::Series;
        // L'étagère sort de `self` le temps du dessin ; les actions s'appliquent ensuite.
        let mut shelf = std::mem::take(if series { &mut self.series } else { &mut self.movies });
        let card = if shelf.open.is_some() { CARD_W.min(full.width() * 0.5) } else { 0.0 };
        let (left, right) = full.split_left_right_at_x(full.right() - card);
        let mut act = None;
        let view = self.view;

        region(ui, Rect::from_min_max(left.min + vec2(16.0, 16.0), left.max - vec2(16.0, 0.0)), |ui| {
            let width = ui.available_width();
            let (all, hint) = if series { ("Toutes les séries", "Rechercher une série") } else { ("Tous les films", "Rechercher un film") };
            let mut typed = false;
            ui.horizontal(|ui| {
                self.nav(ui);
                let select = 200.0_f32.min(width * 0.25);
                let search_width = (width - 328.0 - select - 24.0).max(80.0);
                let search = field(ui, "recherche-titres", &mut shelf.filter.query, hint, vec2(search_width, 44.0), false);
                if std::mem::take(&mut self.focus_search) {
                    search.request_focus();
                }
                typed = search.changed();
                let names = if series { &self.catalog.series_cats } else { &self.catalog.movie_cats };
                typed |= category(ui, "categorie-titres", select, &mut shelf.filter, names, all, &[Cat::Started, Cat::Favorites]);
            });
            if typed {
                // Une recherche rend toute la place à la grille.
                shelf.filter.stale = true;
                shelf.open = None;
                shelf.anchor = Some((u32::MAX, 0.0)); // titre introuvable : retour en haut
                ui.ctx().request_repaint();
            }
            ui.add_space(8.0);
            act = self.grid(ui, &mut shelf, series);
        });
        if let Some(index) = shelf.open {
            ui.painter().rect_filled(right, 0.0, PANEL);
            let from_card = region(ui, right, |ui| self.card(ui, right, index, series, shelf.season));
            act = from_card.or(act);
        }

        // Un onglet a pu changer d'écran pendant le dessin.
        *(if series { &mut self.series } else { &mut self.movies }) = shelf;
        if self.view != view {
            return;
        }
        match act {
            Some(Act::Toggle(index, y)) => {
                let shelf = if series { &mut self.series } else { &mut self.movies };
                shelf.open = (shelf.open != Some(index)).then_some(index);
                shelf.season = None;
                shelf.anchor = Some((index, y));
                shelf.last_click = Some((index, Instant::now()));
                self.ctx.request_repaint();
            }
            Some(Act::Close) => (if series { &mut self.series } else { &mut self.movies }).close(),
            Some(Act::Season(n)) => self.series.season = Some(n),
            Some(Act::Favorite(key)) => self.toggle_favorite(&key),
            Some(Act::Play(index)) if !series => self.play_movie(index),
            Some(Act::Play(index)) => {
                self.series.open = Some(index);
                let title = self.catalog.series[index as usize].clone();
                if let Some(episode) = self.details(&title, true).and_then(|d| self.resume_episode(&title, &d.episodes)) {
                    self.play_episode(&title, &episode);
                }
            }
            Some(Act::Episode(e)) => self.play_episode(&e.0, &e.1),
            None => {}
        }
    }

    /// Premier épisode non terminé après le dernier regardé, sinon le premier.
    fn resume_episode(&self, series: &Title, episodes: &[Episode]) -> Option<Episode> {
        let point = |e: &Episode| self.resume_point(&format!("e:{}:{}", series.id, e.id));
        let last = episodes.iter().rposition(|e| point(e).is_some());
        let at = match last {
            Some(i) if point(&episodes[i]).is_some_and(|(pos, dur)| pos >= dur) => (i + 1).min(episodes.len() - 1),
            Some(i) => i,
            None => 0,
        };
        episodes.get(at).cloned()
    }

    fn grid(&mut self, ui: &mut Ui, shelf: &mut Shelf, series: bool) -> Option<Act> {
        let list = if series { &self.catalog.series } else { &self.catalog.movies };
        if !self.ready || shelf.filter.stale {
            let text = self.loading.clone().unwrap_or_default();
            paragraph(ui, &text, regular(15.0), MUTED, 2);
            return None;
        }
        if shelf.filter.hits.is_empty() {
            let announced = !if series { &self.catalog.series_cats } else { &self.catalog.movie_cats }.is_empty();
            let text = match (list.is_empty(), shelf.filter.cat) {
                (true, _) if self.loading.is_some() => "Mise à jour du catalogue",
                (true, _) if !self.catalog.missing.is_empty() => &self.catalog.missing,
                (true, _) if announced => "Le serveur annonce ces catégories, mais n'a envoyé aucun titre. Actualise la playlist, avec le bouton à droite de « Séries ».",
                (true, _) if series => "Cette playlist ne contient pas de série.",
                (true, _) => "Cette playlist ne contient pas de film.",
                (_, Cat::Started) => "Rien à reprendre pour l'instant.",
                (_, Cat::Favorites) => "Aucun favori pour l'instant. Ajoute un titre depuis sa fiche.",
                _ => "Aucun titre ne correspond à cette recherche.",
            };
            paragraph(ui, text, regular(15.0), MUTED, 2);
            return None;
        }
        let gap = 20.0;
        let width = ui.available_width() - 12.0;
        let smallest = (ui.ctx().content_rect().width() * 0.142).clamp(132.0, 240.0);
        let columns = (((width + gap) / (smallest + gap)) as usize).max(1);
        let w = (width - gap * (columns - 1) as f32) / columns as f32;
        let row_height = w * 1.5 + 50.0;
        let top = ui.cursor().top();
        let rows = shelf.filter.hits.len().div_ceil(columns);

        let mut area = ScrollArea::vertical().id_salt(("grille", series)).auto_shrink(false);
        if let Some((index, y)) = shelf.anchor.take() {
            let at = shelf.filter.hits.iter().position(|h| *h == index).unwrap_or(0);
            area = area.vertical_scroll_offset(((at / columns) as f32 * (row_height + 24.0) - y).max(0.0));
        }
        ui.spacing_mut().item_spacing.y = 24.0;
        let mut act = None;
        // Hors de l'écran tant que le dessin n'a pas dit le contraire.
        shelf.spot = f32::NAN;
        area.show_rows(ui, row_height, rows, |ui, range| {
            for row in range {
                let (rect, _) = ui.allocate_exact_size(vec2(width, row_height), Sense::hover());
                for col in 0..columns {
                    let Some(index) = shelf.filter.hits.get(row * columns + col).copied() else { break };
                    let cell = Rect::from_min_size(rect.min + vec2(col as f32 * (w + gap) + 3.0, 0.0), vec2(w - 3.0, row_height));
                    let title = &if series { &self.catalog.series } else { &self.catalog.movies }[index as usize];
                    let response = ui.interact(cell, ui.scope_id().with(("titre", index)), Sense::click());
                    response.widget_info(|| WidgetInfo::selected(Role::Button, true, shelf.open == Some(index), &title.name));
                    let poster = Rect::from_min_size(cell.min + vec2(0.0, 3.0), vec2(cell.width(), w * 1.5 - 3.0));
                    match self.images.get(&title.poster, 340) {
                        Some(tex) => picture(ui, &tex, poster, 6, pos2(0.5, 0.5)),
                        None => {
                            ui.painter().rect_filled(poster, 6.0, PANEL);
                            let name = layout(ui.painter(), &title.name, semibold(15.0), MUTED, poster.width() - 24.0, 4);
                            ui.painter().galley(poster.min + vec2(12.0, 12.0), name, MUTED);
                        }
                    }
                    if shelf.open == Some(index) {
                        shelf.spot = cell.top() - top;
                    }
                    if shelf.open == Some(index) || response.has_focus() {
                        let color = if response.has_focus() { ACCENT } else { TEXT };
                        ui.painter().rect_stroke(poster, 6.0, Stroke::new(3.0, color), StrokeKind::Outside);
                    } else if response.hovered() {
                        ui.painter().rect_stroke(poster, 6.0, Stroke::new(1.0, MUTED), StrokeKind::Outside);
                    }
                    if !series && let Some((pos, dur)) = self.resume_point(&format!("m:{}", title.id)) {
                        let bar = Rect::from_min_size(poster.left_bottom() + vec2(8.0, -12.0), vec2(poster.width() - 16.0, 4.0));
                        progress(ui.painter(), bar, (pos / dur) as f32, Color32::from_black_alpha(180));
                    }
                    line(ui.painter(), pos2(cell.left(), poster.bottom() + 8.0), &title.name, semibold(15.0), TEXT, cell.width());
                    line(ui.painter(), pos2(cell.left(), poster.bottom() + 28.0), &title.year, regular(13.0), MUTED, cell.width());
                    if response.clicked() {
                        // La grille bouge au premier clic : le double-clic se rapporte au titre
                        // cliqué d'abord, pas à celui qui a pris sa place.
                        let first = shelf.last_click.filter(|(_, at)| at.elapsed() < Duration::from_millis(400));
                        act = Some(match first {
                            Some((first, _)) => Act::Play(first),
                            None => Act::Toggle(index, cell.top() - top),
                        });
                    }
                }
            }
        });
        act
    }

    fn card(&mut self, ui: &mut Ui, area: Rect, index: u32, series: bool, season: Option<u32>) -> Option<Act> {
        let title = if series { &self.catalog.series } else { &self.catalog.movies }[index as usize].clone();
        let found = self.details(&title, series);
        let loading = found.is_none();
        let d: Details = found.unwrap_or_default();
        let favorite = format!("{}:{}", if series { "s" } else { "m" }, title.id);
        let mut act = None;

        ScrollArea::vertical().id_salt(("fiche", index)).auto_shrink(false).show(ui, |ui| {
            let (banner, _) = ui.allocate_exact_size(vec2(area.width(), area.width() / 1.6), Sense::hover());
            let backdrop = self.images.get(&d.backdrop, 840);
            match backdrop.or_else(|| self.images.get(&title.poster, 340)) {
                Some(tex) => picture(ui, &tex, banner, 0, pos2(0.5, 0.3)),
                None => {
                    ui.painter().rect_filled(banner, 0.0, RAISED);
                }
            }
            Frame::NONE.inner_margin(Margin::symmetric(24, 16)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 14.0);
                paragraph(ui, &title.name, semibold(30.0), TEXT, 3);
                let year = if title.year.is_empty() { &d.year } else { &title.year };
                let facts = [d.genre.as_str(), year.as_str(), &runtime(d.secs)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                paragraph(ui, &facts, regular(15.0), MUTED, 2);
                if loading {
                    paragraph(ui, "Chargement de la fiche", regular(15.0), MUTED, 1);
                }
                paragraph(ui, &d.plot, regular(15.0), TEXT, 12);

                let resume = self.resume_point(&format!("m:{}", title.id)).filter(|_| !series);
                let next = if series { self.resume_episode(&title, &d.episodes) } else { None };
                let main = match (&next, resume) {
                    (Some(e), _) => format!("Lire S{} E{}", e.season, e.num),
                    (None, Some((pos, _))) => format!("Reprendre à {}", duration(pos)),
                    _ => "Lire".into(),
                };
                ui.horizontal(|ui| {
                    let on = self.is_favorite(&favorite);
                    let side = if on { 140.0 } else { 104.0 };
                    if (!series || next.is_some()) && button(ui, &main, vec2(ui.available_width() - side - 8.0, 48.0), Look::Solid) {
                        act = Some(match next.clone() {
                            Some(e) => Act::Episode(Box::new((title.clone(), e))),
                            None => Act::Play(index),
                        });
                    }
                    if button(ui, if on { "Dans ma liste" } else { "Ajouter" }, vec2(side, 48.0), Look::Outline) {
                        act = Some(Act::Favorite(favorite.clone()));
                    }
                });
                if let Some((pos, dur)) = resume {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                    progress(ui.painter(), rect, (pos / dur) as f32, LINE);
                }
                if series {
                    act = self.episodes(ui, &title, &d.episodes, season).or(act.take());
                    if !loading && d.episodes.is_empty() {
                        paragraph(ui, "Le serveur ne donne aucun épisode pour cette série.", regular(15.0), MUTED, 2);
                    }
                }
                for (label, value) in [("Image", &d.video), ("Audio", &d.audio), ("Réalisation", &d.director), ("Avec", &d.cast)] {
                    if !value.is_empty() {
                        let galley = layout(ui.painter(), value, regular(15.0), TEXT, ui.available_width() - 108.0, 4);
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
                        line(ui.painter(), rect.min, label, regular(15.0), MUTED, 100.0);
                        ui.painter().galley(rect.min + vec2(108.0, 0.0), galley, TEXT);
                    }
                }
            });
        });
        let close = Rect::from_min_size(pos2(area.right() - 56.0, area.top() + 12.0), vec2(44.0, 44.0));
        if icon_at(ui, close, Icon::Close, "Fermer la fiche", Some(BG), TEXT) {
            act = Some(Act::Close);
        }
        act
    }

    fn episodes(&self, ui: &mut Ui, title: &Title, all: &[Episode], season: Option<u32>) -> Option<Act> {
        let mut act = None;
        let mut seasons: Vec<u32> = all.iter().map(|e| e.season).collect();
        seasons.dedup();
        let season = season.or_else(|| self.last_season(&title.id, all))?;
        if seasons.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for n in seasons {
                    if tab(ui, &format!("Saison {n}"), 90.0, n == season, RAISED, TEXT) {
                        act = Some(Act::Season(n));
                    }
                }
            });
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for e in all.iter().filter(|e| e.season == season) {
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                // Beaucoup de serveurs répètent la série dans le titre de l'épisode.
                let name = e.title.rsplit(" - ").next().unwrap_or_default().trim();
                let plain = format!("Épisode {}", e.num);
                let name = if name.is_empty() || name.starts_with(&title.name) { &plain } else { name };
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let p = ui.painter();
                if response.hovered() {
                    p.rect_filled(rect, 8.0, RAISED);
                }
                line(p, pos2(rect.left() + 8.0, rect.center().y - 9.0), &e.num.to_string(), regular(15.0), MUTED, 32.0);
                let time = runtime(e.secs);
                let side = if time.is_empty() { 8.0 } else { 74.0 };
                line(p, pos2(rect.left() + 44.0, rect.center().y - 9.0), name, regular(15.0), TEXT, rect.width() - 44.0 - side);
                p.text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, time, regular(13.0), MUTED);
                if let Some((pos, dur)) = self.resume_point(&format!("e:{}:{}", title.id, e.id)) {
                    let bar = Rect::from_min_size(pos2(rect.left() + 44.0, rect.bottom() - 7.0), vec2(rect.width() - 52.0, 3.0));
                    progress(p, bar, (pos / dur) as f32, LINE);
                }
                focus_ring(ui, &response, 8.0);
                if response.clicked() {
                    act = Some(Act::Episode(Box::new((title.clone(), e.clone()))));
                }
            }
        });
        act
    }

    // ------------------------------------------------------------ playlists

    fn connect_view(&mut self, ui: &mut Ui, full: Rect) {
        let split = full.left() + (full.width() * 0.486).max(420.0).min(full.width());
        let image = Rect::from_min_max(pos2(split, full.top()), full.max);
        if image.width() > 80.0 {
            picture(ui, &self.cover.clone(), image, 0, pos2(0.65, 0.5));
        }
        let column = Rect::from_min_max(full.min, pos2(split, full.max.y));
        region(ui, column, |ui| {
            let form = self.cfg.playlists.is_empty() || self.form.adding;
            // Centré en hauteur, d'après la taille mesurée à l'image précédente.
            let id = Id::unique(("hauteur-connexion", form));
            let last: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
            ScrollArea::vertical().id_salt("connexion").auto_shrink(false).show(ui, |ui| {
                ui.add_space(((column.height() - last) / 2.0).max(24.0));
                let used = ui.horizontal(|ui| {
                    ui.add_space((column.width() * 0.1).clamp(20.0, 64.0));
                    let width = (ui.available_width() - 24.0).min(460.0);
                    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 14.0;
                        if form { self.connect_form(ui, width) } else { self.playlists(ui, width) }
                    });
                });
                let height = used.response.rect.height();
                if (height - last).abs() > 1.0 {
                    ui.data_mut(|d| d.insert_temp(id, height));
                    ui.ctx().request_repaint();
                }
                ui.add_space(24.0);
            });
        });
    }

    fn status(&self, ui: &mut Ui) {
        if let Some(text) = &self.loading {
            paragraph(ui, text, regular(15.0), TEXT, 2);
        } else if let Some(text) = &self.load_error {
            paragraph(ui, text, regular(15.0), Color32::from_rgb(0xff, 0x8f, 0x78), 4);
        }
    }

    fn connect_form(&mut self, ui: &mut Ui, width: f32) {
        paragraph(ui, "Ajoute ta playlist", semibold(40.0), TEXT, 2);
        paragraph(ui, "Chaînes, films et séries se chargent en une fois, puis restent disponibles au prochain lancement.", regular(16.0), MUTED, 3);
        ui.add_space(6.0);
        let tabs = ui.allocate_exact_size(vec2(width, 52.0), Sense::hover()).0;
        ui.painter().rect_filled(tabs, 10.0, Color32::from_rgb(0x1b, 0x1b, 0x1d));
        region(ui, tabs.shrink(4.0), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (m3u, label) in [(false, "Xtream Codes"), (true, "Lien M3U")] {
                    if tab(ui, label, (width - 12.0) / 2.0, self.form.m3u == m3u, TEXT, BG) {
                        self.form.m3u = m3u;
                        self.load_error = None;
                    }
                }
            });
        });
        let mut enter = false;
        let mut input = |ui: &mut Ui, label: &str, id: &str, text: &mut String, hint: &str, w: f32, password: bool| {
            ui.allocate_ui_with_layout(vec2(w, 76.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                paragraph(ui, label, regular(15.0), TEXT, 1);
                let r = field(ui, id, text, hint, vec2(w, 48.0), password);
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        };
        let f = &mut self.form;
        if f.m3u {
            input(ui, "Adresse de la playlist, ou fichier déposé ici", "champ-url", &mut f.url, "http://exemple.com/playlist.m3u", width, false);
            input(ui, "Guide des programmes (facultatif)", "champ-epg", &mut f.epg, "http://exemple.com/guide.xml", width, false);
        } else {
            input(ui, "Serveur", "champ-serveur", &mut f.server, "http://exemple.com:8080", width, false);
            let half = (width - 16.0) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                input(ui, "Identifiant", "champ-identifiant", &mut f.user, "", half, false);
                input(ui, "Mot de passe", "champ-passe", &mut f.pass, "", half, true);
            });
        }
        if f.options {
            input(ui, "User-Agent (si ton fournisseur en demande un)", "champ-ua", &mut f.user_agent, source::USER_AGENT, width, false);
        }
        let busy = self.loading.is_some();
        let label = if busy { "Chargement" } else { "Charger le catalogue" };
        if (button(ui, label, vec2(width, 52.0), Look::Solid) || enter) && !busy {
            self.submit_form();
        }
        self.status(ui);
        let hint = if self.form.m3u {
            "Un lien contenant get.php est reconnu comme un compte Xtream : films, séries et guide arrivent avec."
        } else {
            "Tes identifiants sont chiffrés et ne quittent pas cet ordinateur, sauf vers ton serveur."
        };
        paragraph(ui, hint, regular(14.0), MUTED, 3);
        ui.horizontal(|ui| {
            if !self.form.options && button(ui, "Options", vec2(0.0, 40.0), Look::Outline) {
                self.form.options = true;
            }
            if self.form.adding && button(ui, "Annuler", vec2(0.0, 40.0), Look::Quiet) {
                self.form.adding = false;
                self.load_error = None;
            }
        });
    }

    fn playlists(&mut self, ui: &mut Ui, width: f32) {
        paragraph(ui, "Tes playlists", semibold(40.0), TEXT, 1);
        let (mut open, mut refresh, mut remove) = (None, None, None);
        for (i, p) in self.cfg.playlists.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(width, 88.0), Sense::hover());
            let main = Rect::from_min_max(rect.min, pos2(rect.right() - 100.0, rect.bottom()));
            let response = ui.interact(main, ui.scope_id().with(("playlist", i)), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Ouvrir {}", p.name)));
            let active = i == self.cfg.active;
            ui.painter().rect_filled(rect, 8.0, if response.hovered() { RAISED } else { PANEL });
            line(ui.painter(), rect.min + vec2(16.0, 14.0), &p.name, semibold(17.0), TEXT, main.width() - 24.0);
            let about = match &p.source {
                Source::Xtream { user, .. } => format!("Xtream, {user}"),
                Source::M3u { .. } => "Lien M3U".into(),
            };
            let c = &self.catalog;
            let about = if active && c.expires > 0 { format!("{about}, valable jusqu'au {}", source::date(c.expires)) } else { about };
            line(ui.painter(), rect.min + vec2(16.0, 38.0), &about, regular(13.0), MUTED, main.width() - 24.0);
            let content = if active && self.ready {
                format!("{} chaînes, {} films, {} séries", thousands(c.channels.len()), thousands(c.movies.len()), thousands(c.series.len()))
            } else {
                "Clique pour l'ouvrir".into()
            };
            line(ui.painter(), rect.min + vec2(16.0, 57.0), &content, regular(13.0), MUTED, main.width() - 24.0);
            focus_ring(ui, &response, 8.0);
            if response.clicked() {
                open = Some(i);
            }
            let icon = |n: f32| Rect::from_center_size(pos2(rect.right() - 26.0 - 46.0 * n, rect.center().y), vec2(44.0, 44.0));
            ui.push_id(i, |ui| {
                if icon_at(ui, icon(1.0), Icon::Refresh, "Actualiser le catalogue", None, TEXT) {
                    refresh = Some(i);
                }
                if icon_at(ui, icon(0.0), Icon::Trash, "Supprimer cette playlist", None, TEXT) {
                    remove = Some(i);
                }
            });
        }
        self.status(ui);
        ui.horizontal(|ui| {
            if button(ui, "Ajouter une playlist", vec2(0.0, 48.0), Look::Outline) {
                self.form.adding = true;
                self.load_error = None;
            }
        });
        paragraph(ui, concat!("ArloTV ", env!("CARGO_PKG_VERSION")), regular(13.0), MUTED, 1);
        // Suppression confirmée par un second clic : elle emporte favoris et reprises.
        let asked = Id::unique("suppression");
        if let Some(i) = remove {
            let pending: Option<(usize, f64)> = ui.data(|d| d.get_temp(asked));
            let now = ui.input(|i| i.time);
            if pending.is_some_and(|(p, at)| p == i && now - at < 6.0) {
                self.remove_playlist(i);
            } else {
                ui.data_mut(|d| d.insert_temp(asked, (i, now)));
                self.toast("Clique encore une fois sur la corbeille pour supprimer cette playlist, avec ses favoris et ses reprises.");
            }
        } else if let Some(i) = refresh {
            self.refresh_playlist(i);
        } else if let Some(i) = open {
            if i == self.cfg.active && self.ready { self.go(View::Live) } else { self.open_playlist(i) }
        }
    }
}
