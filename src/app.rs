//! État de l'application et logique : catalogue, lecture, reprise, guide, raccourcis.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers, Pos2, Rect, Vec2, ViewportCommand, WindowLevel, pos2, vec2};

use crate::host::{self, Host, Input};
use crate::images::{Images, Pool};
use crate::mpv::{Event, Mpv};
use crate::source::{self, Catalog, Details, Episode, Prog, Title};
use crate::store::{self, Config, Playlist, Source};
use crate::update::{self, Update};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Connect,
    Live,
    Movies,
    Series,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cat {
    All,
    Favorites,
    Started,
    Index(u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Normal,
    Fullscreen,
    Mini,
}

/// Recherche et catégorie d'un écran, avec le résultat gardé d'une image à l'autre.
pub struct Filter {
    pub query: String,
    pub cat: Cat,
    pub hits: Vec<u32>,
    pub stale: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self { query: String::new(), cat: Cat::All, hits: Vec::new(), stale: true }
    }
}

/// Grille de films ou de séries.
#[derive(Default)]
pub struct Shelf {
    pub filter: Filter,
    /// Fiche ouverte (indice dans le catalogue).
    pub open: Option<u32>,
    pub season: Option<u32>,
    /// Affiche à garder en place quand la grille change de largeur : (indice, hauteur à l'écran).
    pub anchor: Option<(u32, f32)>,
    pub last_click: Option<(u32, Instant)>,
    /// Hauteur à l'écran de l'affiche ouverte, NaN si elle a défilé hors de vue.
    pub spot: f32,
}

impl Shelf {
    pub fn close(&mut self) {
        self.anchor = self.open.take().map(|index| (index, self.spot)).filter(|(_, y)| y.is_finite());
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Live { id: String },
    Movie { id: String },
    Episode { series: String, id: String },
}

pub struct Playing {
    pub what: What,
    pub title: String,
    url: String,
    user_agent: String,
    pub loaded: bool,
    pub retries: u32,
    retry_at: Option<Instant>,
    pub error: Option<String>,
    start: f64,
    moved_at: Instant,
    good_since: Option<Instant>,
}

impl Playing {
    pub fn max_retries(&self) -> u32 {
        if matches!(self.what, What::Live { .. }) { 12 } else { 4 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    pub audio: bool,
    pub label: String,
    pub selected: bool,
}

#[derive(Default)]
pub struct Props {
    pub pos: f64,
    pub dur: f64,
    pub paused: bool,
    pub buffering: bool,
    pub width: i64,
    pub height: i64,
    /// Format affiché (16/9 = 1.78), pixels non carrés compris ; 0 tant qu'il est inconnu.
    pub aspect: f32,
    pub fps: f64,
    pub hwdec: String,
    pub tracks: Vec<Track>,
}

#[derive(Default)]
pub struct Form {
    pub m3u: bool,
    pub server: String,
    pub user: String,
    pub pass: String,
    pub url: String,
    pub epg: String,
    pub user_agent: String,
    pub options: bool,
    /// Formulaire affiché alors que des playlists existent déjà.
    pub adding: bool,
}

pub enum Msg {
    Player(Result<Mpv, String>),
    Progress(u64, String),
    Catalog { generation: u64, playlist: Box<Playlist>, result: Result<Catalog, String>, silent: bool },
    Epg(String, Option<Vec<Prog>>),
    Guide(u64, Result<HashMap<String, Vec<Prog>>, String>),
    Details(String, Result<Details, String>),
    Update(Update),
}

pub struct App {
    pub ctx: egui::Context,
    pub cfg: Config,
    dirty: bool,
    saved_at: Instant,
    pub view: View,
    pub mode: Mode,
    restore: Option<(Pos2, Vec2, bool)>,
    /// Plein écran vu par le système à l'image précédente.
    was_fullscreen: bool,
    /// Mini-fenêtre à ouvrir une fois le plein écran quitté ; dernière fois où il a été vu.
    mini_next: Option<Instant>,

    pub host: Host,
    mpv: Option<Mpv>,
    pub mpv_error: Option<String>,
    pub playing: Option<Playing>,
    pub props: Props,
    asked_at: Instant,
    pub tracks_open: bool,
    pub bar_until: Instant,
    pub bar_hovered: bool,

    pub tx: Sender<Msg>,
    rx: Receiver<Msg>,
    generation: u64,
    pub catalog: Catalog,
    pub ready: bool,
    pub loading: Option<String>,
    pub load_error: Option<String>,
    pub toast: Option<(String, Instant)>,
    pub update: Update,
    pub form: Form,

    pub live: Filter,
    pub scroll_to_channel: bool,
    pub focus_search: bool,
    pub movies: Shelf,
    pub series: Shelf,
    digits: String,
    digits_at: Instant,

    api: Pool,
    epg: HashMap<String, (Instant, Vec<Prog>)>,
    epg_pending: HashMap<u64, String>,
    guide: HashMap<String, Vec<Prog>>,
    details: HashMap<String, Details>,
    details_pending: HashSet<String>,
    pub images: Images,
    pub cover: egui::TextureHandle,
}

const OBSERVED: &[&str] = &["pause", "paused-for-cache", "width", "height", "video-out-params/aspect", "container-fps", "hwdec-current", "track-list"];

/// Réglages de mpv communs à tous les systèmes ; `host` y ajoute les siens.
const OPTIONS: &[(&str, &str)] = &[
    // Mise à l'échelle simple : l'essentiel du coût vidéo est le décodage, fait par la carte graphique.
    ("profile", "fast"),
    ("deinterlace", "auto"),
    ("background-color", "#000000"),
    ("idle", "yes"),
    ("config", "no"),
    ("terminal", "no"),
    ("ytdl", "no"),
    ("load-scripts", "no"),
    ("osc", "no"),
    ("osd-level", "0"),
    ("input-default-bindings", "no"),
    ("input-vo-keyboard", "no"),
    ("input-cursor", "no"),
    ("cursor-autohide", "no"),
    ("audio-client-name", "ArloTV"),
    ("audio-display", "no"),
    ("volume-max", "100"),
    ("alang", "fr,fre,fra"),
    // Les flux TS embarquent souvent du télétexte : sous-titres seulement sur demande.
    ("sid", "no"),
    ("cache", "yes"),
    ("cache-pause-wait", "2"),
    ("demuxer-readahead-secs", "25"),
    ("demuxer-max-bytes", "96MiB"),
    ("demuxer-max-back-bytes", "16MiB"),
    ("network-timeout", "15"),
    ("stream-lavf-o", "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=4"),
];

/// Pause entre deux flux : beaucoup d'abonnements n'en acceptent qu'un, et le serveur doit voir
/// l'ancien se fermer. Un zapping rapide n'ouvre ainsi que la dernière chaîne.
const SWITCH_DELAY: Duration = Duration::from_millis(250);
/// Après le plein écran, macOS met un instant à compter de nouveau la place du Dock.
const DOCK_DELAY: Duration = Duration::from_millis(250);
const LOCKED: &str = "Le trousseau de ta session est verrouillé : tes réglages sont intacts, mais illisibles. Ouvre-le, puis relance ArloTV.";
const RETRY_DELAYS: [u64; 5] = [1, 2, 4, 8, 10];

impl App {
    pub fn new(ctx: &egui::Context, window: host::Window) -> Self {
        let (tx, rx) = channel();
        let cfg = store::load_config();
        let host = Host::new(window, ctx);

        let (video, ctx2, tx2) = (host.target(), ctx.clone(), tx.clone());
        std::thread::spawn(move || {
            let wake = ctx2.clone();
            let mpv = Mpv::new(video, OPTIONS, OBSERVED, Box::new(move || wake.request_repaint()));
            let _ = tx2.send(Msg::Player(mpv));
            ctx2.request_repaint();
        });

        let (ctx2, tx2) = (ctx.clone(), tx.clone());
        std::thread::spawn(move || {
            update::clean();
            if let Some(release) = update::check() {
                let _ = tx2.send(Msg::Update(Update::Available(release)));
                ctx2.request_repaint();
            }
        });

        let now = Instant::now();
        let mut app = Self {
            ctx: ctx.clone(),
            dirty: false,
            saved_at: now,
            view: if cfg.playlists.is_empty() { View::Connect } else { View::Live },
            mode: Mode::Normal,
            restore: None,
            was_fullscreen: false,
            mini_next: None,
            host,
            mpv: None,
            mpv_error: None,
            playing: None,
            props: Props::default(),
            asked_at: now,
            tracks_open: false,
            bar_until: now,
            bar_hovered: false,
            tx,
            rx,
            generation: 0,
            catalog: Catalog::default(),
            ready: false,
            loading: None,
            load_error: store::is_locked().then(|| LOCKED.into()),
            toast: None,
            update: Update::None,
            form: Form::default(),
            live: Filter::default(),
            scroll_to_channel: false,
            focus_search: false,
            movies: Shelf::default(),
            series: Shelf::default(),
            digits: String::new(),
            digits_at: now,
            api: Pool::new(2),
            epg: HashMap::new(),
            epg_pending: HashMap::new(),
            guide: HashMap::new(),
            details: HashMap::new(),
            details_pending: HashSet::new(),
            images: Images::new(ctx),
            cover: Images::embedded(ctx, "phare", include_bytes!("../assets/phare.jpg")),
            cfg,
        };
        if !app.cfg.playlists.is_empty() {
            app.cfg.active = app.cfg.active.min(app.cfg.playlists.len() - 1);
            app.open_playlist(app.cfg.active);
        }
        app
    }

    // ------------------------------------------------------------ playlists

    pub fn playlist(&self) -> Option<&Playlist> {
        self.cfg.playlists.get(self.cfg.active)
    }

    fn playlist_mut(&mut self) -> Option<&mut Playlist> {
        self.dirty = true;
        self.cfg.playlists.get_mut(self.cfg.active)
    }

    /// Affiche une playlist enregistrée : copie locale d'abord, mise à jour ensuite si elle date.
    pub fn open_playlist(&mut self, index: usize) {
        self.stop();
        self.cfg.active = index;
        self.dirty = true;
        self.reset_catalog();
        self.view = View::Live;
        self.generation += 1;
        let (generation, playlist, tx, ctx) = (self.generation, self.cfg.playlists[index].clone(), self.tx.clone(), self.ctx.clone());
        self.loading = Some("Ouverture du catalogue".into());
        std::thread::spawn(move || {
            let cached = store::load_catalog::<Catalog>(&playlist.id);
            let fresh = store::catalog_age(&playlist.id).is_some_and(|age| age < Duration::from_secs(12 * 3600));
            let had_cache = cached.is_some();
            let complete = cached.as_ref().is_some_and(Catalog::is_complete);
            if let Some(catalog) = cached {
                let _ = tx.send(Msg::Catalog { generation, playlist: Box::new(playlist.clone()), result: Ok(catalog.index()), silent: true });
                ctx.request_repaint();
            }
            if !fresh || !complete {
                fetch(playlist, None, had_cache, generation, &tx, &ctx);
            }
        });
    }

    pub fn refresh_playlist(&mut self, index: usize) {
        if index != self.cfg.active {
            self.open_playlist(index);
        }
        self.start_fetch(self.cfg.playlists[index].clone(), None, false);
    }

    pub fn remove_playlist(&mut self, index: usize) {
        self.stop();
        let gone = self.cfg.playlists.remove(index);
        store::delete_catalog(&gone.id);
        self.dirty = true;
        self.save();
        self.generation += 1;
        self.loading = None;
        self.reset_catalog();
        self.cfg.active = 0;
        if !self.cfg.playlists.is_empty() {
            self.open_playlist(0);
            self.view = View::Connect;
        }
    }

    pub fn submit_form(&mut self) {
        let f = &self.form;
        let mut link = None;
        let source = if f.m3u {
            let url = f.url.trim().to_owned();
            if url.is_empty() {
                self.load_error = Some("Renseigne l'adresse de la playlist.".into());
                return;
            }
            source::xtream_from_link(&url)
                .inspect(|_| link = Some(Source::M3u { url: url.clone(), epg: f.epg.trim().to_owned() }))
                .unwrap_or(Source::M3u { url, epg: f.epg.trim().to_owned() })
        } else if let Some(found) = source::xtream_from_link(&f.server) {
            found
        } else {
            if f.server.trim().is_empty() || f.user.trim().is_empty() || f.pass.trim().is_empty() {
                self.load_error = Some("Renseigne le serveur, l'identifiant et le mot de passe.".into());
                return;
            }
            Source::Xtream { server: source::clean_server(&f.server), user: f.user.trim().into(), pass: f.pass.trim().into() }
        };
        let address = match &source {
            Source::Xtream { server, .. } => server,
            Source::M3u { url, .. } => url,
        };
        let name = if address.contains("://") {
            address.split("://").nth(1).unwrap_or("").split(['/', ':', '?']).next().unwrap_or("").to_owned()
        } else {
            address.rsplit(['\\', '/']).next().unwrap_or("Playlist").to_owned()
        };
        let playlist = Playlist { id: format!("{:x}", source::now()), name, source, user_agent: f.user_agent.trim().to_owned(), ..Default::default() };
        self.start_fetch(playlist, link, false);
    }

    fn start_fetch(&mut self, playlist: Playlist, fallback: Option<Source>, silent: bool) {
        self.generation += 1;
        self.load_error = None;
        self.loading = Some("Connexion au serveur".into());
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || fetch(playlist, fallback, silent, generation, &tx, &ctx));
    }

    fn reset_catalog(&mut self) {
        self.catalog = Catalog::default();
        self.ready = false;
        self.live = Filter::default();
        self.movies = Shelf::default();
        self.series = Shelf::default();
        self.epg.clear();
        self.guide.clear();
        self.details.clear();
        self.details_pending.clear();
    }

    fn on_catalog(&mut self, playlist: Playlist, result: Result<Catalog, String>, silent: bool) {
        match result {
            Err(e) if silent => self.toast(format!("Catalogue non mis à jour. {e}")),
            Err(e) => {
                self.load_error = Some(e);
                if !self.ready {
                    self.view = View::Connect;
                }
            }
            Ok(catalog) => {
                match self.cfg.playlists.iter().position(|p| p.id == playlist.id) {
                    Some(i) => self.cfg.active = i,
                    None => {
                        self.stop();
                        self.cfg.playlists.push(playlist);
                        self.cfg.active = self.cfg.playlists.len() - 1;
                        self.reset_catalog();
                        self.form = Form::default();
                        self.dirty = true;
                        self.save();
                    }
                }
                // Les indices changent avec le catalogue : refermer les fiches, garder les recherches.
                self.catalog = catalog;
                self.live.stale = true;
                for shelf in [&mut self.movies, &mut self.series] {
                    shelf.filter.stale = true;
                    (shelf.open, shelf.anchor, shelf.last_click) = (None, None, None);
                }
                if !silent && self.view == View::Connect {
                    self.view = View::Live;
                }
                if !self.ready {
                    self.ready = true;
                    self.enter_view();
                }
                if !silent && !self.catalog.missing.is_empty() {
                    self.toast(self.catalog.missing.clone());
                }
                self.load_guide();
            }
        }
    }

    // ------------------------------------------------------------ mise à jour

    pub fn start_update(&mut self) {
        let (Update::Available(release) | Update::Failed(release, _)) = self.update.clone() else { return };
        self.update = Update::Downloading(release.clone(), 0);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let send = |state| {
                let _ = tx.send(Msg::Update(state));
                ctx.request_repaint();
            };
            let result = update::install(&release, &|percent| send(Update::Downloading(release.clone(), percent)));
            send(match result {
                Ok(()) => Update::Ready(release),
                Err(e) => Update::Failed(release, e),
            });
        });
    }

    /// Ferme le flux avant de lancer la nouvelle version : elle rouvrira la même chaîne.
    pub fn restart(&mut self) {
        self.stop();
        self.save();
        match update::restart() {
            Ok(()) => self.ctx.send_viewport_cmd(ViewportCommand::Close),
            Err(e) => {
                self.update = Update::None;
                self.toast(e);
            }
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now() + Duration::from_secs(6)));
    }

    // ------------------------------------------------------------ guide

    fn load_guide(&mut self) {
        let url = self.catalog.epg_url.clone();
        if url.is_empty() || !self.guide.is_empty() {
            return;
        }
        let wanted: HashSet<String> = self.catalog.channels.iter().map(source::epg_key).collect();
        let agent = source::agent(&self.playlist().map(|p| p.user_agent.clone()).unwrap_or_default());
        let (generation, tx, ctx) = (self.generation, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Guide(generation, source::load_xmltv(&agent, &url, &wanted)));
            ctx.request_repaint();
        });
    }

    /// Programme en cours et suivants. Le premier élément peut commencer plus tard.
    pub fn programs(&self, index: usize) -> &[Prog] {
        let channel = &self.catalog.channels[index];
        let list = match self.epg.get(&channel.id) {
            Some((_, list)) => list.as_slice(),
            None => self.guide.get(&source::epg_key(channel)).map_or(&[][..], Vec::as_slice),
        };
        let now = source::now();
        &list[list.partition_point(|p| p.end <= now)..]
    }

    /// Demande le guide d'une chaîne visible (Xtream), au plus une fois par quart d'heure.
    pub fn want_epg(&mut self, index: usize) {
        let Some(Playlist { source: source @ Source::Xtream { .. }, user_agent, .. }) = self.playlist().cloned() else { return };
        let id = self.catalog.channels[index].id.clone();
        let fresh = self.epg.get(&id).is_some_and(|(at, list)| {
            let current = list.iter().any(|p| p.end > source::now());
            at.elapsed() < Duration::from_secs(if current { 900 } else { 240 })
        });
        if fresh || self.epg_pending.values().any(|p| *p == id) {
            return;
        }
        let job = self.epg_pending.keys().max().map_or(0, |n| n + 1);
        self.epg_pending.insert(job, id.clone());
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let dropped = self.api.run(job, move || {
            let list = source::short_epg(&source::agent(&user_agent), &source, &id).ok();
            let _ = tx.send(Msg::Epg(id, list));
            ctx.request_repaint();
        });
        if let Some(job) = dropped {
            self.epg_pending.remove(&job);
        }
    }

    // ------------------------------------------------------------ fiches

    pub fn details(&mut self, title: &Title, series: bool) -> Option<Details> {
        let key = format!("{}{}", if series { "s" } else { "m" }, title.id);
        if let Some(d) = self.details.get(&key) {
            return Some(d.clone());
        }
        if !title.episodes.is_empty() || !title.url.is_empty() {
            return Some(Details { episodes: title.episodes.clone(), ..Default::default() });
        }
        if self.details_pending.insert(key.clone())
            && let Some(p) = self.playlist().cloned()
        {
            let (tx, ctx, id) = (self.tx.clone(), self.ctx.clone(), title.id.clone());
            std::thread::spawn(move || {
                let agent = source::agent(&p.user_agent);
                let result = if series { source::series_details(&agent, &p.source, &id) } else { source::movie_details(&agent, &p.source, &id) };
                let _ = tx.send(Msg::Details(key, result));
                ctx.request_repaint();
            });
        }
        None
    }

    pub fn resume_point(&self, key: &str) -> Option<(f64, f64)> {
        self.playlist()?.resume.get(key).map(|(pos, dur, _)| (*pos, *dur))
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.playlist().is_some_and(|p| p.favorites.contains(key))
    }

    pub fn toggle_favorite(&mut self, key: &str) {
        if let Some(p) = self.playlist_mut()
            && !p.favorites.remove(key)
        {
            p.favorites.insert(key.to_owned());
        }
        self.live.stale |= self.live.cat == Cat::Favorites;
        self.movies.filter.stale |= self.movies.filter.cat == Cat::Favorites;
        self.series.filter.stale |= self.series.filter.cat == Cat::Favorites;
    }

    /// Saison à montrer à l'ouverture : celle du dernier épisode regardé.
    pub fn last_season(&self, series: &str, episodes: &[Episode]) -> Option<u32> {
        let resume = &self.playlist()?.resume;
        episodes
            .iter()
            .filter_map(|e| resume.get(&format!("e:{series}:{}", e.id)).map(|r| (r.2, e.season)))
            .max()
            .map(|(_, season)| season)
            .or(episodes.first().map(|e| e.season))
    }

    // ------------------------------------------------------------ recherche

    pub fn refilter(&mut self) {
        let empty = Playlist::default();
        let playlist = self.cfg.playlists.get(self.cfg.active).unwrap_or(&empty);
        let words = |q: &str| source::fold(q).split_whitespace().map(str::to_owned).collect::<Vec<_>>();

        if self.live.stale {
            let (words, cat) = (words(&self.live.query), self.live.cat);
            let keep = |c: &source::Channel| {
                (match cat {
                    Cat::All | Cat::Started => true,
                    Cat::Favorites => playlist.favorites.contains(&format!("c:{}", c.id)),
                    Cat::Index(i) => c.cat == i,
                }) && (words.iter().all(|w| c.key.contains(w)) || words.first().is_some_and(|w| words.len() == 1 && *w == c.num.to_string()))
            };
            self.live.hits = (0u32..).zip(&self.catalog.channels).filter(|(_, c)| keep(c)).map(|(i, _)| i).collect();
            self.live.stale = false;
        }
        for (shelf, list, tag) in [(&mut self.movies, &self.catalog.movies, "m"), (&mut self.series, &self.catalog.series, "s")] {
            let filter = &mut shelf.filter;
            if !filter.stale {
                continue;
            }
            let (words, cat) = (words(&filter.query), filter.cat);
            let started = |t: &Title| {
                if tag == "m" {
                    playlist.resume.get(&format!("m:{}", t.id)).map(|r| r.2)
                } else {
                    let prefix = format!("e:{}:", t.id);
                    playlist.resume.range(prefix.clone()..).take_while(|(k, _)| k.starts_with(&prefix)).map(|(_, r)| r.2).max()
                }
            };
            let keep = |t: &Title| {
                (match cat {
                    Cat::All => true,
                    Cat::Favorites => playlist.favorites.contains(&format!("{tag}:{}", t.id)),
                    Cat::Started => started(t).is_some(),
                    Cat::Index(i) => t.cat == i,
                }) && words.iter().all(|w| t.key.contains(w))
            };
            filter.hits = (0u32..).zip(list).filter(|(_, t)| keep(t)).map(|(i, _)| i).collect();
            if cat == Cat::Started {
                filter.hits.sort_by_key(|i| std::cmp::Reverse(started(&list[*i as usize])));
            }
            filter.stale = false;
        }
    }

    // ------------------------------------------------------------ lecture

    /// Vrai pendant la lecture d'un film ou d'un épisode : le lecteur prend toute la fenêtre.
    pub fn watching(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| !matches!(p.what, What::Live { .. }))
    }

    pub fn current_channel(&self) -> Option<usize> {
        let id = match &self.playing.as_ref()?.what {
            What::Live { id } => id,
            _ => return None,
        };
        self.catalog.channels.iter().position(|c| c.id == *id)
    }

    pub fn play_channel(&mut self, index: usize) {
        let channel = self.catalog.channels[index].clone();
        let what = What::Live { id: channel.id.clone() };
        if self.playing.as_ref().is_some_and(|p| p.what == what && p.error.is_none()) {
            return;
        }
        let ext = self.catalog.live_ext.clone();
        let Some(p) = self.playlist_mut() else { return };
        p.last_channel = channel.id.clone();
        let url = source::stream_url(&p.source, "live", &channel.id, &ext, &channel.url);
        self.start(what, channel.name, url, channel.user_agent, 0.0);
    }

    pub fn play_movie(&mut self, index: u32) {
        let movie = self.catalog.movies[index as usize].clone();
        let Some(p) = self.playlist() else { return };
        let url = source::stream_url(&p.source, "movie", &movie.id, &movie.ext, &movie.url);
        let start = self.resume_point(&format!("m:{}", movie.id)).map_or(0.0, |r| r.0);
        self.start(What::Movie { id: movie.id }, movie.name, url, String::new(), start);
    }

    pub fn play_episode(&mut self, series: &Title, episode: &Episode) {
        let Some(p) = self.playlist() else { return };
        let url = source::stream_url(&p.source, "series", &episode.id, &episode.ext, &episode.url);
        let start = self
            .resume_point(&format!("e:{}:{}", series.id, episode.id))
            .filter(|(pos, dur)| pos < dur)
            .map_or(0.0, |r| r.0);
        let title = format!("{}, saison {} épisode {}", series.name, episode.season, episode.num);
        self.start(What::Episode { series: series.id.clone(), id: episode.id.clone() }, title, url, String::new(), start);
    }

    /// Épisode suivant celui en cours, avec sa série.
    pub fn next_episode(&self) -> Option<(Title, Episode)> {
        let What::Episode { series, id } = &self.playing.as_ref()?.what else { return None };
        let title = self.catalog.series.iter().find(|t| t.id == *series)?;
        let list = match self.details.get(&format!("s{series}")) {
            Some(d) => &d.episodes,
            None => &title.episodes,
        };
        let at = list.iter().position(|e| e.id == *id)?;
        Some((title.clone(), list.get(at + 1)?.clone()))
    }

    fn start(&mut self, what: What, title: String, url: String, user_agent: String, start: f64) {
        self.remember_position();
        self.props = Props { fps: 0.0, ..Default::default() };
        self.tracks_open = false;
        let ok = source::is_stream(&url);
        let switching = ok && self.playing.is_some();
        self.playing = Some(Playing {
            what,
            title,
            url,
            user_agent,
            loaded: false,
            retries: 0,
            retry_at: None,
            error: (!ok).then(|| "Cette adresse de flux n'est pas lisible.".to_owned()),
            start,
            moved_at: Instant::now(),
            good_since: None,
        });
        if switching && let (Some(mpv), Some(p)) = (&self.mpv, &mut self.playing) {
            mpv.command(&["stop"]);
            p.retry_at = Some(Instant::now() + SWITCH_DELAY);
            self.ctx.request_repaint_after(SWITCH_DELAY);
        } else {
            self.send_load();
        }
    }

    fn send_load(&mut self) {
        let Some(p) = &mut self.playing else { return };
        p.loaded = false;
        p.retry_at = None;
        p.moved_at = Instant::now();
        if p.error.is_some() {
            return;
        }
        let Some(mpv) = &self.mpv else { return };
        let playlist_ua = self.cfg.playlists.get(self.cfg.active).map_or("", |p| p.user_agent.as_str());
        let agents = [p.user_agent.as_str(), playlist_ua, source::USER_AGENT];
        mpv.set("user-agent", agents.into_iter().find(|a| !a.is_empty()).unwrap_or_default());
        mpv.set("start", &if p.start > 0.0 { format!("{:.1}", p.start) } else { "none".into() });
        mpv.set("pause", "no");
        mpv.command(&["loadfile", &p.url, "replace"]);
    }

    pub fn stop(&mut self) {
        self.remember_position();
        self.playing = None;
        self.props = Props::default();
        self.tracks_open = false;
        if let Some(mpv) = &self.mpv {
            mpv.command(&["stop"]);
        }
    }

    pub fn retry(&mut self) {
        if let Some(p) = &mut self.playing {
            (p.error, p.retries) = (None, 0);
        }
        self.send_load();
    }

    /// Retour du lecteur vers la grille.
    pub fn leave_player(&mut self) {
        self.stop();
        if self.mode == Mode::Fullscreen {
            self.set_mode(Mode::Normal);
        }
        self.save();
    }

    fn remember_position(&mut self) {
        let (pos, dur) = (self.props.pos, self.props.dur);
        let key = match self.playing.as_ref().map(|p| &p.what) {
            Some(What::Movie { id }) => format!("m:{id}"),
            Some(What::Episode { series, id }) => format!("e:{series}:{id}"),
            _ => return,
        };
        if dur < 60.0 {
            return;
        }
        let done = pos > dur * 0.95;
        let Some(p) = self.playlist_mut() else { return };
        if done && key.starts_with("m:") {
            p.resume.remove(&key);
        } else if done || pos > 30.0 {
            p.resume.insert(key, (if done { dur } else { pos }, dur, source::now()));
        }
        self.movies.filter.stale |= self.movies.filter.cat == Cat::Started;
        self.series.filter.stale |= self.series.filter.cat == Cat::Started;
    }

    fn on_ended(&mut self, error: Option<String>) {
        let (pos, dur) = (self.props.pos, self.props.dur);
        let Some(p) = &mut self.playing else { return };
        if p.retry_at.is_some() {
            return; // fin de l'ancien flux, le nouveau n'est pas encore demandé
        }
        let live = matches!(p.what, What::Live { .. });
        // Fin réelle d'un film, et non coupure réseau en plein milieu.
        if !live && error.is_none() && p.loaded && (dur <= 0.0 || pos >= dur - 60.0) {
            self.props.pos = dur;
            match self.next_episode() {
                Some((series, episode)) => self.play_episode(&series, &episode),
                None => self.leave_player(),
            }
            return;
        }
        self.schedule_retry();
    }

    fn schedule_retry(&mut self) {
        let pos = self.props.pos;
        let Some(p) = &mut self.playing else { return };
        let live = matches!(p.what, What::Live { .. });
        if !live && pos > 5.0 {
            p.start = pos;
        }
        p.loaded = false;
        p.good_since = None;
        if p.retries >= p.max_retries() {
            p.error = Some(if live { "Cette chaîne ne répond pas.".into() } else { "Impossible de lire cette vidéo.".into() });
            if let Some(mpv) = &self.mpv {
                mpv.command(&["stop"]);
            }
            return;
        }
        let delay = RETRY_DELAYS[(p.retries as usize).min(RETRY_DELAYS.len() - 1)];
        p.retry_at = Some(Instant::now() + Duration::from_secs(delay));
        p.retries += 1;
    }

    pub fn toggle_pause(&mut self) {
        if self.playing.as_ref().is_some_and(|p| p.error.is_some()) {
            self.retry();
        } else if let (Some(mpv), Some(p)) = (&self.mpv, &mut self.playing) {
            self.props.paused = !self.props.paused;
            p.moved_at = Instant::now();
            mpv.set("pause", if self.props.paused { "yes" } else { "no" });
        }
    }

    pub fn seek_to(&mut self, pos: f64) {
        if let (Some(mpv), true) = (&self.mpv, self.watching()) {
            self.props.pos = pos.clamp(0.0, (self.props.dur - 2.0).max(0.0));
            mpv.command(&["seek", &format!("{:.1}", self.props.pos), "absolute+keyframes"]);
            if let Some(p) = &mut self.playing {
                p.moved_at = Instant::now();
            }
        }
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.cfg.volume = volume.clamp(0.0, 100.0);
        self.cfg.muted = false;
        self.push_volume();
    }

    pub fn toggle_mute(&mut self) {
        self.cfg.muted = !self.cfg.muted;
        self.push_volume();
    }

    fn push_volume(&mut self) {
        self.dirty = true;
        if let Some(mpv) = &self.mpv {
            mpv.set("volume", &format!("{:.0}", self.cfg.volume));
            mpv.set("mute", if self.cfg.muted { "yes" } else { "no" });
        }
    }

    pub fn toggle_fill(&mut self) {
        self.cfg.fill = !self.cfg.fill;
        self.dirty = true;
        self.push_fill();
    }

    fn push_fill(&self) {
        if let Some(mpv) = &self.mpv {
            mpv.set("panscan", if self.cfg.fill { "1" } else { "0" });
        }
    }

    /// `None` coupe les sous-titres.
    pub fn select_track(&mut self, audio: bool, id: Option<i64>) {
        if let Some(mpv) = &self.mpv {
            mpv.set(if audio { "aid" } else { "sid" }, &id.map_or("no".into(), |i| i.to_string()));
        }
    }

    pub fn zap(&mut self, step: isize) {
        self.refilter();
        let hits = &self.live.hits;
        if hits.is_empty() {
            return;
        }
        let current = self.current_channel().and_then(|c| hits.iter().position(|h| *h as usize == c));
        let at = match current {
            Some(i) => (i as isize + step).rem_euclid(hits.len() as isize) as usize,
            None => 0,
        };
        let index = hits[at] as usize;
        self.scroll_to_channel = true;
        self.play_channel(index);
        self.show_bar();
    }

    pub fn pending_digits(&self) -> Option<&str> {
        (!self.digits.is_empty()).then_some(self.digits.as_str())
    }

    fn commit_digits(&mut self) {
        let wanted: u32 = std::mem::take(&mut self.digits).parse().unwrap_or(0);
        match self.catalog.channels.iter().position(|c| c.num == wanted) {
            Some(i) => {
                self.scroll_to_channel = true;
                self.play_channel(i);
            }
            None => self.toast(format!("Aucune chaîne numéro {wanted}.")),
        }
    }

    // ------------------------------------------------------------ vues et fenêtre

    pub fn go(&mut self, view: View) {
        if view == self.view {
            return;
        }
        // Un seul flux ouvert à la fois : le direct s'arrête quand on quitte son écran.
        self.stop();
        self.view = view;
        self.load_error = None;
        self.enter_view();
    }

    fn enter_view(&mut self) {
        if self.view != View::Live || !self.ready || self.playing.is_some() || self.catalog.channels.is_empty() {
            return;
        }
        let last = self.playlist().map(|p| p.last_channel.clone()).unwrap_or_default();
        let index = self.catalog.channels.iter().position(|c| c.id == last);
        self.scroll_to_channel = true;
        self.play_channel(index.unwrap_or(0));
    }

    pub fn show_bar(&mut self) {
        self.bar_until = Instant::now() + Duration::from_secs(3);
    }

    pub fn bar_visible(&self) -> bool {
        self.mode == Mode::Normal
            || (self.mode == Mode::Fullscreen
                && (Instant::now() < self.bar_until || self.bar_hovered || self.tracks_open || !self.digits.is_empty()))
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mini_next = None;
        if mode == self.mode || (mode != Mode::Normal && self.playing.is_none()) {
            return;
        }
        if mode == Mode::Mini && self.host.in_fullscreen_space() {
            self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            self.set_mode(Mode::Normal);
            self.mini_next = Some(Instant::now());
            return;
        }
        let send = |c: ViewportCommand| self.ctx.send_viewport_cmd(c);
        let (pos, size, maximized) = self.ctx.input(|i| {
            let v = i.viewport();
            (
                v.outer_rect.map_or(pos2(80.0, 80.0), |r| r.min),
                v.inner_rect.map_or(vec2(1280.0, 800.0), |r| r.size()),
                v.maximized.unwrap_or(false),
            )
        });
        match (self.mode, mode) {
            (Mode::Fullscreen, _) => send(ViewportCommand::Fullscreen(false)),
            (Mode::Mini, _) => {
                send(ViewportCommand::WindowLevel(WindowLevel::Normal));
                send(ViewportCommand::Decorations(true));
                send(ViewportCommand::MinInnerSize(crate::MIN_SIZE));
                if let Some((pos, size, maximized)) = self.restore.take() {
                    send(ViewportCommand::InnerSize(size));
                    send(ViewportCommand::OuterPosition(pos));
                    send(ViewportCommand::Maximized(maximized));
                }
            }
            _ => {}
        }
        match mode {
            Mode::Fullscreen => {
                send(ViewportCommand::Fullscreen(true));
                self.show_bar();
            }
            Mode::Mini => {
                if self.mode == Mode::Normal {
                    self.restore = Some((pos, size, maximized));
                }
                let scale = self.ctx.pixels_per_point();
                let [_, _, right, bottom] = self.host.work_area().map(|v| v as f32 / scale);
                // La mini-fenêtre prend le format de l'image : pas de bandes noires.
                let aspect = if self.props.aspect > 0.0 { self.props.aspect.clamp(1.0, 3.0) } else { 16.0 / 9.0 };
                let size = vec2(480.0, (480.0 / aspect).round());
                send(ViewportCommand::Maximized(false));
                send(ViewportCommand::Decorations(false));
                send(ViewportCommand::MinInnerSize(vec2(240.0, 135.0)));
                send(ViewportCommand::InnerSize(size));
                send(ViewportCommand::OuterPosition(pos2(right - size.x - 16.0, bottom - size.y - 16.0)));
                send(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
            }
            Mode::Normal => {}
        }
        self.tracks_open = false;
        self.mode = mode;
        host::DRAG_WINDOW.store(mode == Mode::Mini, Relaxed);
        host::WATCH_MOVES.store(mode == Mode::Fullscreen, Relaxed);
    }

    /// macOS anime le plein écran, et permet d'en sortir sans passer par l'app.
    fn follow_fullscreen(&mut self) {
        let shown = self.ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);
        if self.mode == Mode::Fullscreen && self.was_fullscreen && !shown {
            self.set_mode(Mode::Normal);
        }
        self.was_fullscreen = shown;
        let Some(seen) = self.mini_next else { return };
        if self.host.in_fullscreen_space() {
            self.mini_next = Some(Instant::now());
        } else if seen.elapsed() >= DOCK_DELAY {
            return self.set_mode(Mode::Mini);
        }
        self.ctx.request_repaint_after(DOCK_DELAY / 5);
    }

    pub fn toggle_fullscreen(&mut self) {
        self.set_mode(if self.mode == Mode::Fullscreen { Mode::Normal } else { Mode::Fullscreen });
    }

    /// Vrai quand mpv a une image à montrer.
    pub fn has_picture(&self) -> bool {
        self.props.width > 0 && self.playing.as_ref().is_some_and(|p| p.loaded && p.error.is_none())
    }

    pub fn place_video(&mut self, area: Option<(Rect, f32)>) {
        let scale = self.ctx.pixels_per_point();
        let px = |v: f32| (v * scale).round() as i32;
        let placed = area.filter(|_| self.has_picture()).map(|(r, cut)| {
            let (x, y) = (px(r.left()), px(r.top()));
            ([x, y, px(r.right()) - x, px(r.bottom()) - y], px(cut))
        });
        self.host.place(placed.map(|p| p.0), placed.map_or(0, |p| p.1));
    }

    // ------------------------------------------------------------ boucle

    pub fn tick(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Player(Ok(mpv)) => {
                    self.mpv = Some(mpv);
                    self.push_volume();
                    self.push_fill();
                    self.send_load();
                }
                Msg::Player(Err(e)) => self.mpv_error = Some(e),
                Msg::Update(state) => {
                    self.update = state;
                    // Un film en cours ne se coupe pas : le bandeau attendra le retour à la grille.
                    if matches!(self.update, Update::Ready(_)) && !self.watching() {
                        self.restart();
                    }
                }
                Msg::Progress(g, text) if g == self.generation => self.loading = Some(text),
                Msg::Catalog { generation, playlist, result, silent } if generation == self.generation => {
                    self.loading = None;
                    self.on_catalog(*playlist, result, silent);
                }
                Msg::Epg(id, list) => {
                    self.epg_pending.retain(|_, p| *p != id);
                    let old = self.epg.remove(&id).map(|e| e.1);
                    self.epg.insert(id, (Instant::now(), list.or(old).unwrap_or_default()));
                }
                Msg::Guide(g, result) if g == self.generation => match result {
                    Ok(guide) => self.guide = guide,
                    Err(e) => self.toast(format!("Guide des programmes indisponible. {e}")),
                },
                Msg::Details(key, result) => match result {
                    Ok(d) => {
                        self.details.insert(key, d);
                    }
                    // Fiche vide plutôt qu'attente sans fin : la lecture reste possible.
                    Err(e) => {
                        self.details.insert(key, Details { plot: e, ..Default::default() });
                    }
                },
                _ => {}
            }
        }
        while let Some(event) = self.mpv.as_ref().and_then(Mpv::poll) {
            match event {
                Event::Loaded => {
                    // mpv n'annonce que les changements : deux flux de même taille n'en feraient aucun.
                    if let Some(mpv) = &self.mpv {
                        OBSERVED.iter().for_each(|name| mpv.ask(name));
                    }
                    if let Some(p) = &mut self.playing {
                        p.loaded = true;
                        p.good_since = Some(Instant::now());
                        p.moved_at = Instant::now();
                    }
                }
                Event::Ended(error) => self.on_ended(error),
                Event::Property(name, value) => self.on_property(&name, value),
            }
        }
        self.watch_playback();
        self.follow_fullscreen();
        self.on_inputs();
        self.shortcuts();
        if !self.digits.is_empty() {
            if self.digits_at.elapsed() > Duration::from_millis(1300) {
                self.commit_digits();
            } else {
                self.ctx.request_repaint_after(Duration::from_millis(400));
            }
        }
        if let Some((_, until)) = self.toast {
            match until.checked_duration_since(Instant::now()) {
                Some(left) => self.ctx.request_repaint_after(left),
                None => self.toast = None,
            }
        }
        if self.dirty && self.saved_at.elapsed() > Duration::from_secs(30) {
            self.save();
        }
        // Avancement des programmes du guide.
        self.ctx.request_repaint_after(Duration::from_secs(20));
        host::hide_cursor(self.mode == Mode::Fullscreen && !self.bar_visible());
        self.host.keep_awake(self.has_picture() && !self.props.paused);
        if self.mode == Mode::Fullscreen
            && let Some(left) = self.bar_until.checked_duration_since(Instant::now())
        {
            self.ctx.request_repaint_after(left + Duration::from_millis(20));
        }
    }

    fn on_property(&mut self, name: &str, value: Option<String>) {
        let p = &mut self.props;
        let number = || value.as_deref().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        match name {
            "time-pos" => {
                let pos = number();
                if (pos - p.pos).abs() > 0.05 {
                    if let Some(playing) = &mut self.playing {
                        playing.moved_at = Instant::now();
                    }
                    p.pos = pos;
                }
            }
            "duration" => p.dur = number(),
            "pause" => p.paused = value.as_deref() == Some("yes"),
            "paused-for-cache" => p.buffering = value.as_deref() == Some("yes"),
            "width" => p.width = number() as i64,
            "height" => p.height = number() as i64,
            "video-out-params/aspect" => p.aspect = number() as f32,
            "container-fps" => p.fps = number(),
            "hwdec-current" => p.hwdec = value.unwrap_or_default(),
            "track-list" => p.tracks = parse_tracks(value.as_deref().unwrap_or("[]")),
            _ => {}
        }
    }

    /// Relance un flux coupé ou figé, et demande la position une fois par seconde (l'observer
    /// en continu réveillerait l'interface à chaque image).
    fn watch_playback(&mut self) {
        let Some(p) = &mut self.playing else { return };
        if p.error.is_some() || self.mpv.is_none() {
            return;
        }
        self.ctx.request_repaint_after(Duration::from_secs(1));
        if let Some(at) = p.retry_at {
            match at.checked_duration_since(Instant::now()) {
                Some(left) => self.ctx.request_repaint_after(left),
                None => self.send_load(),
            }
            return;
        }
        let live = matches!(p.what, What::Live { .. });
        if p.good_since.is_some_and(|t| t.elapsed() > Duration::from_secs(20)) {
            p.retries = 0;
        }
        let limit = if !p.loaded { 30 } else if live { 12 } else { 25 };
        if !self.props.paused && p.moved_at.elapsed() > Duration::from_secs(limit) {
            self.schedule_retry();
            return;
        }
        if p.loaded && self.asked_at.elapsed() >= Duration::from_millis(900) {
            self.asked_at = Instant::now();
            if let Some(mpv) = &self.mpv {
                mpv.ask("time-pos");
                if !live {
                    mpv.ask("duration");
                }
            }
        }
    }

    fn on_inputs(&mut self) {
        for input in host::take_inputs() {
            match input {
                Input::Click => self.ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                }),
                Input::DoubleClick if self.mode == Mode::Mini => self.set_mode(Mode::Normal),
                Input::DoubleClick => self.toggle_fullscreen(),
                Input::Move => self.show_bar(),
                Input::Wheel(steps) => {
                    self.set_volume(self.cfg.volume + 5.0 * steps as f64);
                    self.show_bar();
                }
            }
        }
    }

    fn shortcuts(&mut self) {
        let hit = |key: Key| self.ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if hit(Key::F11) {
            return self.toggle_fullscreen();
        }
        // Ctrl sous Windows, Commande sous macOS.
        if self.ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            if self.mode == Mode::Normal && !self.watching() && self.view != View::Connect {
                self.cfg.list_open |= self.view == View::Live;
                self.focus_search = true;
            }
            return;
        }
        if self.ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if hit(Key::Escape) {
            match self.mode {
                Mode::Fullscreen | Mode::Mini => self.set_mode(Mode::Normal),
                Mode::Normal if self.watching() => self.leave_player(),
                Mode::Normal if self.view == View::Movies => self.movies.close(),
                Mode::Normal if self.view == View::Series => self.series.close(),
                Mode::Normal => {}
            }
            return;
        }
        if self.playing.is_none() {
            return;
        }
        let live = !self.watching();
        if hit(Key::Space) {
            self.toggle_pause();
            self.show_bar();
        } else if hit(Key::F) {
            self.toggle_fullscreen();
        } else if hit(Key::Z) {
            self.toggle_fill();
        } else if hit(Key::M) {
            self.toggle_mute();
            self.show_bar();
        } else if hit(Key::Plus) || hit(Key::Equals) || (!live && hit(Key::ArrowUp)) {
            self.set_volume(self.cfg.volume + 5.0);
            self.show_bar();
        } else if hit(Key::Minus) || (!live && hit(Key::ArrowDown)) {
            self.set_volume(self.cfg.volume - 5.0);
            self.show_bar();
        } else if live && (hit(Key::PageUp) || hit(Key::ArrowUp)) {
            self.zap(-1);
        } else if live && (hit(Key::PageDown) || hit(Key::ArrowDown)) {
            self.zap(1);
        } else if live && hit(Key::L) {
            self.cfg.list_open = !self.cfg.list_open;
            self.dirty = true;
        } else if !live && hit(Key::ArrowLeft) {
            self.seek_to(self.props.pos - 10.0);
            self.show_bar();
        } else if !live && hit(Key::ArrowRight) {
            self.seek_to(self.props.pos + 10.0);
            self.show_bar();
        } else if live {
            const DIGITS: [Key; 10] =
                [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
            for (n, key) in DIGITS.into_iter().enumerate() {
                if self.digits.len() < 5 && hit(key) {
                    self.digits.push((b'0' + n as u8) as char);
                    self.digits_at = Instant::now();
                }
            }
        }
    }

    pub fn save(&mut self) {
        self.saved_at = Instant::now();
        self.dirty = false;
        if let Err(e) = store::save_config(&self.cfg) {
            self.toast(format!("Réglages non enregistrés : {e}"));
        }
    }

    pub fn shutdown(&mut self) {
        self.remember_position();
        self.save();
        self.playing = None;
        self.mpv = None;
    }
}

/// Charge une playlist puis l'enregistre. `fallback` : lien d'origine, si l'API Xtream est coupée.
fn fetch(mut playlist: Playlist, fallback: Option<Source>, silent: bool, generation: u64, tx: &Sender<Msg>, ctx: &egui::Context) {
    let progress = |text: &str| {
        let _ = tx.send(Msg::Progress(generation, text.to_owned()));
        ctx.request_repaint();
    };
    let mut result = source::load(&playlist.source, &playlist.user_agent, &progress);
    if result.is_err()
        && let Some(link) = fallback
        && let Ok(catalog) = source::load(&link, &playlist.user_agent, &progress)
    {
        playlist.source = link;
        result = Ok(catalog);
    }
    let result = result.map(|catalog| {
        // Sans copie locale, l'app marche encore : elle rechargera au prochain lancement.
        let _ = store::save_catalog(&playlist.id, &catalog);
        catalog.index()
    });
    let _ = tx.send(Msg::Catalog { generation, playlist: Box::new(playlist), result, silent });
    ctx.request_repaint();
}

fn parse_tracks(json: &str) -> Vec<Track> {
    let list: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    list.iter()
        .filter_map(|t| {
            let kind = t["type"].as_str()?;
            if !matches!(kind, "audio" | "sub") {
                return None;
            }
            let id = t["id"].as_i64()?;
            let lang = t["lang"].as_str().map(language).unwrap_or_default();
            let title = t["title"].as_str().unwrap_or("").trim().to_owned();
            let label = match (lang.is_empty(), title.is_empty()) {
                (true, true) => format!("Piste {id}"),
                (false, true) => lang,
                (true, false) => title,
                (false, false) => format!("{lang}, {title}"),
            };
            Some(Track { id, audio: kind == "audio", label, selected: t["selected"].as_bool().unwrap_or(false) })
        })
        .collect()
}

pub fn language(code: &str) -> String {
    let name = match code.to_lowercase().split('-').next().unwrap_or("") {
        "fr" | "fre" | "fra" => "Français",
        "en" | "eng" => "Anglais",
        "es" | "spa" => "Espagnol",
        "de" | "ger" | "deu" => "Allemand",
        "it" | "ita" => "Italien",
        "pt" | "por" => "Portugais",
        "nl" | "dut" | "nld" => "Néerlandais",
        "ar" | "ara" => "Arabe",
        "tr" | "tur" => "Turc",
        "ru" | "rus" => "Russe",
        "ja" | "jpn" => "Japonais",
        "pl" | "pol" => "Polonais",
        "und" | "" => "",
        _ => return code.to_owned(),
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pistes_mpv() {
        let t = parse_tracks(
            r#"[{"id":1,"type":"video"},{"id":1,"type":"audio","lang":"fre","selected":true},
                {"id":2,"type":"audio"},{"id":1,"type":"sub","lang":"en","title":"SDH","selected":false}]"#,
        );
        assert_eq!(t.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), ["Français", "Piste 2", "Anglais, SDH"]);
        assert!(t[0].selected && t[0].audio && !t[2].audio);
        assert!(parse_tracks("pas du json").is_empty());
    }
}
