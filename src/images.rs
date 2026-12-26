//! Affiches : téléchargées seulement quand elles deviennent visibles, réduites à la taille
//! d'affichage, puis oubliées quand elles ne servent plus.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

type Job = Box<dyn FnOnce() + Send>;

/// Petit groupe de threads. Dernier arrivé, premier servi : ce qui est à l'écran passe avant
/// ce qui a déjà défilé, et les demandes trop anciennes sont abandonnées.
pub struct Pool(Arc<(Mutex<Vec<(u64, Job)>>, Condvar)>);

const MAX_WAITING: usize = 120;

impl Pool {
    pub fn new(threads: usize) -> Self {
        let shared: Arc<(Mutex<Vec<(u64, Job)>>, Condvar)> = Arc::default();
        for _ in 0..threads {
            let shared = shared.clone();
            std::thread::spawn(move || {
                loop {
                    let (_, job) = {
                        let (queue, ready) = &*shared;
                        let mut queue = queue.lock().unwrap();
                        loop {
                            match queue.pop() {
                                Some(job) => break job,
                                None => queue = ready.wait(queue).unwrap(),
                            }
                        }
                    };
                    // Une image malformée ne doit pas emporter le thread.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                }
            });
        }
        Self(shared)
    }

    /// Renvoie l'identifiant d'une demande abandonnée, s'il y en a une.
    pub fn run(&self, id: u64, job: impl FnOnce() + Send + 'static) -> Option<u64> {
        let (queue, ready) = &*self.0;
        let mut queue = queue.lock().unwrap();
        queue.push((id, Box::new(job)));
        ready.notify_one();
        (queue.len() > MAX_WAITING).then(|| queue.remove(0).0)
    }
}

enum State {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct Images {
    ctx: egui::Context,
    pool: Pool,
    tx: Sender<(u64, Option<ColorImage>)>,
    rx: Receiver<(u64, Option<ColorImage>)>,
    entries: HashMap<u64, (State, u64)>,
    frame: u64,
    agent: ureq::Agent,
}

/// Images gardées en mémoire graphique.
const KEEP: usize = 160;

fn key(url: &str, width: u32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (url, width).hash(&mut h);
    h.finish()
}

fn decode(bytes: &[u8], width: u32) -> Option<ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    limits.max_alloc = Some(256 << 20);
    reader.limits(limits);
    let mut img = reader.decode().ok()?;
    if img.width() > width {
        let height = (img.height() as u64 * width as u64 / img.width() as u64).max(1) as u32;
        img = img.resize_exact(width, height, image::imageops::FilterType::Triangle);
    }
    let rgba = img.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &rgba))
}

impl Images {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        Self { ctx: ctx.clone(), pool: Pool::new(4), tx, rx, entries: HashMap::new(), frame: 0, agent: crate::source::agent("") }
    }

    pub fn embedded(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
        ctx.load_texture(name, decode(bytes, 4000).unwrap_or_default(), TextureOptions::LINEAR)
    }

    /// À appeler une fois par image affichée : range les images reçues, libère les anciennes.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        while let Ok((id, img)) = self.rx.try_recv() {
            let state = match img {
                Some(img) => State::Ready(self.ctx.load_texture(format!("affiche-{id}"), img, TextureOptions::LINEAR)),
                None => State::Failed,
            };
            self.entries.insert(id, (state, self.frame));
        }
        let ready = self.entries.values().filter(|(s, _)| matches!(s, State::Ready(_))).count();
        if ready > KEEP {
            let mut ages: Vec<u64> = self.entries.values().filter(|(s, _)| matches!(s, State::Ready(_))).map(|e| e.1).collect();
            ages.sort_unstable();
            let oldest_kept = ages[ages.len() - KEEP / 2].min(self.frame.saturating_sub(1));
            self.entries.retain(|_, (s, used)| !matches!(s, State::Ready(_)) || *used >= oldest_kept);
        }
    }

    /// Texture de l'image si elle est prête ; sinon la demande.
    pub fn get(&mut self, url: &str, width: u32) -> Option<TextureHandle> {
        let lower = url.get(..8).unwrap_or("").to_ascii_lowercase();
        if !lower.starts_with("http://") && !lower.starts_with("https://") {
            return None;
        }
        let id = key(url, width);
        if let Some((state, used)) = self.entries.get_mut(&id) {
            *used = self.frame;
            return if let State::Ready(t) = state { Some(t.clone()) } else { None };
        }
        self.entries.insert(id, (State::Loading, self.frame));
        let (tx, ctx, agent, url) = (self.tx.clone(), self.ctx.clone(), self.agent.clone(), url.to_owned());
        let dropped = self.pool.run(id, move || {
            let img = crate::source::download(&agent, &url, 16 << 20).ok().and_then(|b| decode(&b, width));
            let _ = tx.send((id, img));
            ctx.request_repaint();
        });
        if let Some(id) = dropped {
            self.entries.remove(&id);
        }
        None
    }
}
