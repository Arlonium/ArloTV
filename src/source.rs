//! Lecture des playlists : API Xtream Codes, fichiers M3U et guides XMLTV.
//!
//! Les serveurs IPTV ne respectent aucun schéma strict. Règle générale : une entrée
//! illisible est ignorée, seules les erreurs de réseau ou d'accès remontent.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::{Value, value::RawValue};

use crate::store::Source;

pub const NO_CAT: u32 = u32::MAX;

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Channel {
    pub num: u32,
    pub id: String,
    pub name: String,
    pub cat: u32,
    /// Identifiant dans le guide XMLTV (vide : on cherche par nom).
    pub epg: String,
    /// Adresse directe (M3U) ; vide pour Xtream, où elle se construit.
    pub url: String,
    pub user_agent: String,
    #[serde(skip)]
    pub key: String,
}

#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Title {
    pub id: String,
    pub name: String,
    pub year: String,
    pub poster: String,
    pub cat: u32,
    pub added: i64,
    pub ext: String,
    pub url: String,
    /// Épisodes connus d'avance (séries d'une playlist M3U).
    pub episodes: Vec<Episode>,
    #[serde(skip)]
    pub key: String,
}

#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq)]
pub struct Episode {
    pub id: String,
    pub season: u32,
    pub num: u32,
    pub title: String,
    pub ext: String,
    pub url: String,
    pub secs: u32,
}

#[derive(Clone, Default, Debug)]
pub struct Details {
    pub plot: String,
    pub genre: String,
    pub year: String,
    pub secs: u32,
    pub video: String,
    pub audio: String,
    pub cast: String,
    pub director: String,
    pub backdrop: String,
    pub episodes: Vec<Episode>,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Prog {
    pub start: i64,
    pub end: i64,
    pub title: String,
    pub desc: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub channels: Vec<Channel>,
    pub movies: Vec<Title>,
    pub series: Vec<Title>,
    pub channel_cats: Vec<String>,
    pub movie_cats: Vec<String>,
    pub series_cats: Vec<String>,
    pub epg_url: String,
    /// Extension des flux en direct acceptée par le serveur (`ts` ou `m3u8`).
    pub live_ext: String,
    /// Fin d'abonnement annoncée par le serveur (0 : inconnue).
    pub expires: i64,
    /// Rubriques que le serveur n'a pas données, à dire à l'écran.
    #[serde(default)]
    pub missing: String,
}

impl Catalog {
    /// Faux si le serveur annonce des catégories dont le contenu n'a pas été reçu.
    pub fn is_complete(&self) -> bool {
        self.missing.is_empty()
            && (self.channel_cats.is_empty() || !self.channels.is_empty())
            && (self.movie_cats.is_empty() || !self.movies.is_empty())
            && (self.series_cats.is_empty() || !self.series.is_empty())
    }

    /// Prépare les clés de recherche, qui ne sont pas enregistrées.
    pub fn index(mut self) -> Self {
        for c in &mut self.channels {
            c.key = fold(&c.name);
        }
        for t in self.movies.iter_mut().chain(&mut self.series) {
            t.key = fold(&t.name);
        }
        self
    }
}

// ---------------------------------------------------------------- texte et temps

/// Minuscules sans accents, pour comparer et chercher.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => out.push('a'),
            'ç' | 'č' | 'ć' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' | 'ě' | 'ę' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ı' => out.push('i'),
            'ñ' | 'ń' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => out.push('o'),
            'š' | 'ş' | 'ș' => out.push('s'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'ž' | 'ź' | 'ż' => out.push('z'),
            'ğ' => out.push('g'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            '\u{300}'..='\u{36f}' => {}
            c => out.push(c),
        }
    }
    out
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn utc_offset() -> i64 {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| unsafe {
        use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        let mut tz: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let extra = match GetTimeZoneInformation(&mut tz) {
            1 => tz.StandardBias,
            2 => tz.DaylightBias,
            _ => 0,
        };
        -60 * (tz.Bias + extra) as i64
    })
}

/// Heure locale « 21:18 ».
pub fn clock(ts: i64) -> String {
    let t = (ts + utc_offset()).rem_euclid(86_400);
    format!("{:02}:{:02}", t / 3600, t % 3600 / 60)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Date locale « 14/03/2027 ».
pub fn date(ts: i64) -> String {
    let days = (ts + utc_offset()).div_euclid(86_400);
    let (mut y, mut m) = (1970 + days / 366, 12);
    while days_from_civil(y + 1, 1, 1) <= days {
        y += 1;
    }
    while days_from_civil(y, m, 1) > days {
        m -= 1;
    }
    format!("{:02}/{m:02}/{y}", days - days_from_civil(y, m, 1) + 1)
}

/// Date XMLTV : `20261226204500 +0100`.
fn xmltv_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 12 {
        return None;
    }
    let n = |a: usize, b: usize| digits.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    let local = days_from_civil(n(0, 4), n(4, 6), n(6, 8)) * 86_400 + n(8, 10) * 3600 + n(10, 12) * 60 + n(12, 14);
    let zone = s[digits.len()..].trim();
    let offset = match (zone.chars().next(), zone.get(1..3), zone.get(3..5)) {
        (Some(sign @ ('+' | '-')), Some(h), Some(m)) => {
            let secs = h.parse::<i64>().unwrap_or(0) * 3600 + m.parse::<i64>().unwrap_or(0) * 60;
            if sign == '-' { -secs } else { secs }
        }
        _ => 0,
    };
    Some(local - offset)
}

/// « Titre (2024) » ou « Titre - 2024 » → (« Titre », « 2024 »).
fn split_year(name: &str) -> (String, String) {
    let name = name.trim();
    let bare = name.strip_suffix(')').unwrap_or(name);
    if let Some(at) = bare.len().checked_sub(4)
        && let Some(year) = bare.get(at..)
        && year.parse::<u32>().is_ok_and(|y| (1900..2100).contains(&y))
    {
        let title = bare[..at].trim_end();
        for sep in ['(', '-'] {
            if let Some(title) = title.strip_suffix(sep)
                && (sep == '(') == (bare.len() != name.len())
                && !title.trim().is_empty()
            {
                return (title.trim().to_owned(), year.to_owned());
            }
        }
    }
    (name.to_owned(), String::new())
}

/// « Ma série S02 E05 » → (« Ma série », 2, 5).
fn split_episode(name: &str) -> Option<(String, u32, u32)> {
    let b = name.as_bytes();
    let digits = |mut i: usize| {
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        (i > start && i - start <= 4).then(|| (name[start..i].parse::<u32>().unwrap_or(0), i))
    };
    for i in 0..b.len() {
        let boundary = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        if boundary
            && b[i].eq_ignore_ascii_case(&b's')
            && let Some((season, mut j)) = digits(i + 1)
        {
            while b.get(j).is_some_and(|c| matches!(c, b' ' | b'.' | b'-' | b'_')) {
                j += 1;
            }
            if b.get(j).is_some_and(|c| c.eq_ignore_ascii_case(&b'e'))
                && let Some((episode, _)) = digits(j + 1)
            {
                let title = name[..i].trim_end_matches([' ', '-', '.', '_', '|']).trim();
                return (!title.is_empty()).then(|| (title.to_owned(), season, episode));
            }
        }
    }
    None
}

/// Texte en base64 (guide Xtream), ou tel quel si ce n'en est pas.
fn unbase64(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits, mut count) = (0u32, 0, 0);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return s.trim().to_owned(),
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        count += 1;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    match String::from_utf8(out) {
        Ok(text) if count % 4 != 1 && !text.chars().any(|c| c.is_control() && !c.is_whitespace()) => text.trim().to_owned(),
        _ => s.trim().to_owned(),
    }
}

fn hash_id(s: &str) -> String {
    let h = s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(if b[i] == b'+' { b' ' } else { b[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Seuls les flux réseau sont lus : une playlist ne doit pas pouvoir ouvrir un fichier du PC.
pub fn is_stream(url: &str) -> bool {
    let scheme = url.split("://").next().unwrap_or("").to_ascii_lowercase();
    url.contains("://")
        && ["http", "https", "rtmp", "rtmps", "rtsp", "rtp", "udp", "mms", "mmsh", "srt"].contains(&scheme.as_str())
}

// ---------------------------------------------------------------- réseau

pub const USER_AGENT: &str = concat!("ArloTV/", env!("CARGO_PKG_VERSION"));

pub fn agent(user_agent: &str) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let ua = if user_agent.is_empty() { USER_AGENT } else { user_agent };
    ureq::Agent::config_builder()
        .user_agent(ua)
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// Message d'erreur sans l'adresse, qui contient les identifiants.
fn explain(e: ureq::Error) -> String {
    use ureq::Error as E;
    match e {
        E::StatusCode(c @ (401 | 403)) => {
            format!("Le serveur refuse l'accès ({c}). Vérifie les identifiants, ou renseigne un User-Agent.")
        }
        E::StatusCode(404) => "Adresse introuvable sur ce serveur (404).".into(),
        E::StatusCode(c) => format!("Le serveur a répondu par une erreur ({c}). Réessaie plus tard."),
        E::BadUri(_) | E::Http(_) => "Cette adresse n'est pas valide.".into(),
        E::HostNotFound => "Serveur introuvable. Vérifie l'adresse et ta connexion.".into(),
        E::Timeout(_) => "Le serveur met trop de temps à répondre.".into(),
        E::ConnectionFailed | E::Io(_) => "Connexion au serveur impossible.".into(),
        E::NativeTls(_) | E::Tls(_) => "Connexion sécurisée refusée par le serveur.".into(),
        _ => "Le serveur a envoyé une réponse inattendue.".into(),
    }
}

/// Ouvre une adresse web, ou un fichier local choisi par l'utilisateur. Décompresse le gzip.
pub fn open(agent: &ureq::Agent, url: &str) -> Result<Box<dyn BufRead>, String> {
    let lower = url.to_ascii_lowercase();
    let raw: Box<dyn Read> = if lower.starts_with("http://") || lower.starts_with("https://") {
        let response = agent.get(url).call().map_err(explain)?;
        Box::new(response.into_body().into_with_config().limit(1 << 31).reader())
    } else {
        Box::new(std::fs::File::open(url.trim_matches('"')).map_err(|e| format!("Fichier illisible : {e}"))?)
    };
    let mut reader = BufReader::with_capacity(1 << 16, raw);
    let gz = reader.fill_buf().map_err(|_| "Connexion interrompue.".to_owned())?.starts_with(&[0x1f, 0x8b]);
    Ok(if gz { Box::new(BufReader::new(flate2::bufread::MultiGzDecoder::new(reader))) } else { Box::new(reader) })
}

pub fn download(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let response = agent.get(url).call().map_err(explain)?;
    response.into_body().into_with_config().limit(limit).read_to_vec().map_err(explain)
}

// ---------------------------------------------------------------- adresses

/// Reconnaît un lien `get.php?username=…&password=…` : c'est un compte Xtream.
pub fn xtream_from_link(link: &str) -> Option<Source> {
    let (base, query) = link.trim().split_once('?')?;
    let server = base.strip_suffix("/get.php").or_else(|| base.strip_suffix("/player_api.php"))?;
    let param = |name: &str| {
        query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| percent_decode(v))
    };
    let (user, pass) = (param("username")?, param("password")?);
    (!user.is_empty()).then(|| Source::Xtream { server: clean_server(server), user, pass })
}

pub fn clean_server(server: &str) -> String {
    let s = server.trim().trim_end_matches('/');
    let s = s.strip_suffix("/player_api.php").or_else(|| s.strip_suffix("/get.php")).unwrap_or(s);
    if s.contains("://") { s.to_owned() } else { format!("http://{s}") }
}

fn api(source: &Source, action: &str) -> String {
    let Source::Xtream { server, user, pass } = source else { return String::new() };
    format!("{server}/player_api.php?username={}&password={}{action}", percent_encode(user), percent_encode(pass))
}

/// Adresse de lecture. `kind` : `live`, `movie` ou `series`.
pub fn stream_url(source: &Source, kind: &str, id: &str, ext: &str, direct: &str) -> String {
    match source {
        _ if !direct.is_empty() => direct.to_owned(),
        Source::Xtream { server, user, pass } => {
            let ext = if ext.is_empty() { "mp4" } else { ext };
            format!("{server}/{kind}/{}/{}/{}.{}", percent_encode(user), percent_encode(pass), percent_encode(id), percent_encode(ext))
        }
        Source::M3u { .. } => String::new(),
    }
}

// ---------------------------------------------------------------- JSON tolérant

/// N'importe quelle valeur JSON simple, lue comme du texte.
fn to_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => (*b as u8).to_string(),
        Value::Array(a) => a.iter().map(to_text).find(|s| !s.is_empty()).unwrap_or_default(),
        _ => String::new(),
    }
}

fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Value::deserialize(d).map(|v| to_text(&v))
}

/// Identifiant : `1234`, `"1234"` et `"1234.0"` désignent la même chose.
fn ident<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    text(d).map(|s| s.strip_suffix(".0").map(str::to_owned).unwrap_or(s))
}

fn number(s: &str) -> i64 {
    s.trim().parse::<f64>().map_or(0, |n| n as i64)
}

fn first(v: &Value, names: &[&str]) -> String {
    names.iter().map(|n| to_text(&v[*n])).find(|s| !s.is_empty()).unwrap_or_default()
}

/// Liste d'objets : `{}` vaut une liste vide, une entrée illisible est sautée.
fn parse_list<T: DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>, String> {
    let body = String::from_utf8_lossy(bytes);
    let body = body.trim_start_matches('\u{feff}').trim();
    let raws: Vec<&RawValue> = match serde_json::from_str(body) {
        Ok(list) => list,
        Err(_) => match serde_json::from_str::<HashMap<String, &RawValue>>(body) {
            Ok(map) => map.into_values().collect(),
            Err(_) if body.is_empty() || body == "null" || body == "false" => Vec::new(),
            Err(_) => return Err("Le serveur a envoyé une réponse illisible.".into()),
        },
    };
    Ok(raws.into_iter().filter_map(|r| serde_json::from_str(r.get()).ok()).collect())
}

#[derive(Deserialize)]
struct RawCategory {
    #[serde(deserialize_with = "ident")]
    category_id: String,
    #[serde(default, deserialize_with = "text")]
    category_name: String,
}

/// Chaîne, film ou série. Les panneaux répètent un même champ sous plusieurs noms (`releaseDate` et
/// `release_date`, `added` et `last_modified`) : prendre le premier rempli.
#[derive(Deserialize)]
#[serde(try_from = "Value")]
struct RawStream {
    stream_id: String,
    num: String,
    name: String,
    category_id: String,
    epg_channel_id: String,
    stream_icon: String,
    added: String,
    container_extension: String,
    year: String,
}

impl TryFrom<Value> for RawStream {
    type Error = &'static str;

    fn try_from(v: Value) -> Result<Self, Self::Error> {
        // `1234`, `"1234"` et `"1234.0"` désignent la même chose.
        let ident = |names: &[&str]| {
            let s = first(&v, names);
            s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
        };
        let stream_id = ident(&["stream_id", "series_id"]);
        if stream_id.is_empty() {
            return Err("sans identifiant");
        }
        Ok(Self {
            stream_id,
            num: ident(&["num"]),
            name: first(&v, &["name", "title"]),
            category_id: ident(&["category_id"]),
            epg_channel_id: first(&v, &["epg_channel_id"]),
            stream_icon: first(&v, &["stream_icon", "cover"]),
            added: first(&v, &["added", "last_modified"]),
            container_extension: first(&v, &["container_extension"]),
            year: first(&v, &["year", "releaseDate", "release_date"]),
        })
    }
}

fn year_of(s: &str) -> String {
    s.get(..4).filter(|y| y.parse::<u32>().is_ok_and(|y| (1900..2100).contains(&y))).unwrap_or("").to_owned()
}

// ---------------------------------------------------------------- Xtream

pub fn load(source: &Source, user_agent: &str, progress: &dyn Fn(&str)) -> Result<Catalog, String> {
    let agent = agent(user_agent);
    match source {
        Source::Xtream { .. } => load_xtream(&agent, source, progress),
        Source::M3u { url, epg } => {
            progress("Téléchargement de la playlist");
            let mut catalog = parse_m3u(open(&agent, url)?)?;
            if !epg.is_empty() {
                catalog.epg_url = epg.clone();
            }
            Ok(catalog)
        }
    }
}

fn load_xtream(agent: &ureq::Agent, source: &Source, progress: &dyn Fn(&str)) -> Result<Catalog, String> {
    progress("Connexion au serveur");
    let get = |action: &str| download(agent, &api(source, action), 1 << 30);
    let login: Value = serde_json::from_slice(&get("")?)
        .map_err(|_| "Ce serveur ne répond pas comme un serveur Xtream Codes.".to_owned())?;
    let info = &login["user_info"];
    if info.is_null() || to_text(&info["auth"]) == "0" {
        return Err("Identifiant ou mot de passe refusé par le serveur.".into());
    }
    let expires = number(&to_text(&info["exp_date"]));
    match to_text(&info["status"]).to_lowercase().as_str() {
        "expired" => return Err(format!("Cet abonnement a expiré le {}.", date(expires))),
        "banned" | "disabled" => return Err("Ce compte a été désactivé par le fournisseur.".into()),
        _ => {}
    }
    let formats = info["allowed_output_formats"].as_array().cloned().unwrap_or_default();
    let live_ext = if formats.is_empty() || formats.iter().any(|f| f == "ts") { "ts" } else { "m3u8" };
    let mut catalog = Catalog { expires, live_ext: live_ext.into(), ..Default::default() };

    // Une rubrique absente (pas de films, par exemple) ne doit pas bloquer les autres.
    let section = |label: &str, cats: &str, items: &str| -> Result<(Vec<String>, HashMap<String, u32>, Vec<RawStream>), String> {
        progress(label);
        let raw_cats: Vec<RawCategory> = get(cats).and_then(|b| parse_list(&b)).unwrap_or_default();
        let ids = raw_cats.iter().enumerate().map(|(i, c)| (c.category_id.clone(), i as u32)).collect();
        let names = raw_cats.into_iter().map(|c| c.category_name).collect();
        Ok((names, ids, parse_list(&get(items)?)?))
    };

    let live = section("Chargement des chaînes", "&action=get_live_categories", "&action=get_live_streams");
    let movies = section("Chargement des films", "&action=get_vod_categories", "&action=get_vod_streams");
    let series = section("Chargement des séries", "&action=get_series_categories", "&action=get_series");
    if let (Err(e), Err(_), Err(_)) = (&live, &movies, &series) {
        return Err(e.clone());
    }
    let failed = [("chaînes", live.as_ref().err()), ("films", movies.as_ref().err()), ("séries", series.as_ref().err())];
    catalog.missing = failed.iter().filter_map(|(what, e)| e.map(|e| format!("Pas de {what} : {e}"))).collect::<Vec<_>>().join(" ");

    if let Ok((names, ids, items)) = live {
        catalog.channel_cats = names;
        catalog.channels = items
            .into_iter()
            .enumerate()
            .map(|(i, s)| Channel {
                num: u32::try_from(number(&s.num)).ok().filter(|n| *n > 0).unwrap_or(i as u32 + 1),
                cat: ids.get(&s.category_id).copied().unwrap_or(NO_CAT),
                id: s.stream_id,
                name: s.name,
                epg: s.epg_channel_id,
                ..Default::default()
            })
            .collect();
    }
    let titles = |ids: HashMap<String, u32>, items: Vec<RawStream>| {
        let mut list: Vec<Title> = items
            .into_iter()
            .map(|s| {
                let (name, year) = split_year(&s.name);
                Title {
                    id: s.stream_id,
                    name,
                    year: if year.is_empty() { year_of(&s.year) } else { year },
                    poster: s.stream_icon,
                    cat: ids.get(&s.category_id).copied().unwrap_or(NO_CAT),
                    added: number(&s.added),
                    ext: s.container_extension,
                    ..Default::default()
                }
            })
            .collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.added));
        list
    };
    if let Ok((names, ids, items)) = movies {
        catalog.movie_cats = names;
        catalog.movies = titles(ids, items);
    }
    if let Ok((names, ids, items)) = series {
        catalog.series_cats = names;
        catalog.series = titles(ids, items);
    }
    if catalog.channels.is_empty() && catalog.movies.is_empty() && catalog.series.is_empty() {
        return Err("Le compte est valide, mais le serveur n'a renvoyé aucun contenu.".into());
    }
    Ok(catalog)
}

pub fn movie_details(agent: &ureq::Agent, source: &Source, id: &str) -> Result<Details, String> {
    let bytes = download(agent, &api(source, &format!("&action=get_vod_info&vod_id={}", percent_encode(id))), 1 << 24)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| "Fiche illisible.".to_owned())?;
    Ok(details(&v["info"]))
}

pub fn series_details(agent: &ureq::Agent, source: &Source, id: &str) -> Result<Details, String> {
    let bytes = download(agent, &api(source, &format!("&action=get_series_info&series_id={}", percent_encode(id))), 1 << 26)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| "Fiche illisible.".to_owned())?;
    let mut d = details(&v["info"]);
    collect_episodes(&v["episodes"], 1, &mut d.episodes);
    d.episodes.sort_by_key(|e| (e.season, e.num));
    Ok(d)
}

fn details(info: &Value) -> Details {
    let (video, audio) = (&info["video"], &info["audio"]);
    let height = number(&to_text(&video["height"]));
    let width = number(&to_text(&video["width"]));
    let quality = match width.max(height * 16 / 9) {
        0 => String::new(),
        w if w >= 3200 => "4K".into(),
        w if w >= 1800 => "1080p".into(),
        w if w >= 1200 => "720p".into(),
        _ => format!("{height}p"),
    };
    let codec = |v: &Value| {
        let c = to_text(&v["codec_name"]);
        match c.as_str() {
            "h264" => "H.264".to_owned(),
            "hevc" => "HEVC".to_owned(),
            _ => c.to_uppercase(),
        }
    };
    let join = |a: String, b: String| [a, b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    Details {
        plot: first(info, &["plot", "description"]),
        genre: first(info, &["genre"]),
        year: year_of(&first(info, &["releasedate", "releaseDate", "release_date", "year"])),
        secs: number(&to_text(&info["duration_secs"])).try_into().unwrap_or(0),
        video: join(quality, codec(video)),
        audio: join(codec(audio), to_text(&audio["tags"]["language"])),
        cast: first(info, &["cast", "actors"]),
        director: first(info, &["director"]),
        backdrop: first(info, &["backdrop_path", "movie_image", "cover_big"]),
        episodes: Vec::new(),
    }
}

/// `episodes` arrive sous trois formes : objet par saison, tableau de tableaux ou tableau plat.
fn collect_episodes(v: &Value, season: u32, out: &mut Vec<Episode>) {
    match v {
        Value::Object(o) if o.contains_key("id") => {
            let id = to_text(&v["id"]);
            let info = &v["info"];
            let own_season = number(&to_text(&v["season"]));
            out.push(Episode {
                id: id.strip_suffix(".0").map(str::to_owned).unwrap_or(id),
                season: if own_season > 0 { own_season as u32 } else { season },
                num: number(&to_text(&v["episode_num"])).try_into().unwrap_or(0),
                title: to_text(&v["title"]),
                ext: to_text(&v["container_extension"]),
                url: String::new(),
                secs: number(&to_text(&info["duration_secs"])).try_into().unwrap_or(0),
            });
        }
        Value::Object(o) => o.iter().for_each(|(k, x)| collect_episodes(x, k.parse().unwrap_or(season), out)),
        Value::Array(a) => a.iter().for_each(|x| collect_episodes(x, season, out)),
        _ => {}
    }
}

/// Programmes en cours et à venir d'une chaîne Xtream.
pub fn short_epg(agent: &ureq::Agent, source: &Source, id: &str) -> Result<Vec<Prog>, String> {
    let url = api(source, &format!("&action=get_short_epg&stream_id={}&limit=6", percent_encode(id)));
    Ok(parse_short_epg(&download(agent, &url, 1 << 22)?))
}

fn parse_short_epg(bytes: &[u8]) -> Vec<Prog> {
    let v: Value = serde_json::from_slice(bytes).unwrap_or_default();
    let mut list: Vec<Prog> = v["epg_listings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| Prog {
            start: number(&to_text(&e["start_timestamp"])),
            end: number(&to_text(&e["stop_timestamp"])),
            title: unbase64(&to_text(&e["title"])),
            desc: unbase64(&to_text(&e["description"])),
        })
        .filter(|p| p.end > p.start && p.start > 0)
        .collect();
    list.sort_by_key(|p| p.start);
    list
}

// ---------------------------------------------------------------- M3U

/// Attributs `cle="valeur"` puis nom après la virgule d'une ligne `#EXTINF`.
fn parse_extinf(line: &str) -> (HashMap<String, String>, String) {
    let (mut attrs, mut rest) = (HashMap::new(), line);
    while let Some(eq) = rest.find("=\"") {
        // Une virgule avant l'attribut suivant : on est déjà dans le nom.
        let key_start = rest[..eq].rfind([' ', ',', ':']).map_or(0, |i| i + 1);
        let value = &rest[eq + 2..];
        let Some(end) = value.find('"') else { break };
        attrs.insert(rest[key_start..eq].to_ascii_lowercase(), value[..end].trim().to_owned());
        rest = &value[end + 1..];
    }
    (attrs, rest.split_once(',').map_or("", |(_, name)| name).trim().to_owned())
}

pub fn parse_m3u(mut reader: Box<dyn BufRead>) -> Result<Catalog, String> {
    #[derive(Default)]
    struct Cats(Vec<String>, HashMap<String, u32>);
    impl Cats {
        fn id(&mut self, name: &str) -> u32 {
            if name.is_empty() {
                return NO_CAT;
            }
            *self.1.entry(name.to_owned()).or_insert_with(|| {
                self.0.push(name.to_owned());
                self.0.len() as u32 - 1
            })
        }
    }

    let mut catalog = Catalog::default();
    let (mut live, mut films, mut shows) = (Cats::default(), Cats::default(), Cats::default());
    let mut show_index: HashMap<String, usize> = HashMap::new();
    let (mut attrs, mut name) = (HashMap::new(), String::new());
    let (mut group, mut user_agent) = (String::new(), String::new());
    let (mut recognized, mut raw) = (false, Vec::new());

    loop {
        raw.clear();
        if reader.read_until(b'\n', &mut raw).map_err(|_| "Connexion interrompue pendant le téléchargement.".to_owned())? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(head) = line.strip_prefix("#EXTM3U") {
            recognized = true;
            let (a, _) = parse_extinf(head);
            if let Some(url) = a.get("url-tvg").or_else(|| a.get("x-tvg-url")) {
                catalog.epg_url = url.split(',').next().unwrap_or("").trim().to_owned();
            }
        } else if let Some(info) = line.strip_prefix("#EXTINF:") {
            recognized = true;
            (attrs, name) = parse_extinf(info);
        } else if let Some(g) = line.strip_prefix("#EXTGRP:") {
            group = g.trim().to_owned();
        } else if let Some(ua) = line.strip_prefix("#EXTVLCOPT:http-user-agent=") {
            user_agent = ua.trim().to_owned();
        } else if !line.starts_with('#') {
            if !recognized {
                return Err("Ce lien ne renvoie pas une playlist M3U.".into());
            }
            // Forme Kodi : `http://…|User-Agent=…`
            let (url, options) = line.split_once('|').unwrap_or((line, ""));
            if let Some((_, ua)) = options.split('&').filter_map(|o| o.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case("user-agent")) {
                user_agent = percent_decode(ua);
            }
            let attrs = std::mem::take(&mut attrs);
            let attr = |k: &str| attrs.get(k).cloned().unwrap_or_default();
            let mut label = std::mem::take(&mut name);
            if label.is_empty() {
                label = attr("tvg-name");
            }
            let mut cat = attr("group-title");
            if cat.is_empty() {
                cat = std::mem::take(&mut group);
            }
            group.clear();
            let ua = std::mem::take(&mut user_agent);
            if !is_stream(url) || label.is_empty() {
                continue;
            }
            let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
            let ext = path.rsplit_once('.').map(|(_, e)| e.to_owned()).unwrap_or_default();
            let file = ["mp4", "mkv", "avi", "mov", "m4v", "wmv", "mpg", "mpeg"].contains(&ext.as_str());
            let vod = file || path.contains("/movie/") || path.contains("/series/");
            match split_episode(&label).filter(|_| vod) {
                Some((show, season, num)) => {
                    let id = hash_id(&format!("{cat}\n{show}"));
                    let at = *show_index.entry(id.clone()).or_insert_with(|| {
                        let (name, year) = split_year(&show);
                        catalog.series.push(Title { id, name, year, poster: attr("tvg-logo"), cat: shows.id(&cat), ..Default::default() });
                        catalog.series.len() - 1
                    });
                    catalog.series[at].episodes.push(Episode { id: hash_id(url), season, num, title: label, ext, url: url.to_owned(), secs: 0 });
                }
                None if vod => {
                    let (name, year) = split_year(&label);
                    catalog.movies.push(Title { id: hash_id(url), name, year, poster: attr("tvg-logo"), cat: films.id(&cat), ext, url: url.to_owned(), ..Default::default() });
                }
                None => {
                    let num = attr("tvg-chno").parse().unwrap_or(catalog.channels.len() as u32 + 1);
                    catalog.channels.push(Channel { num, id: hash_id(url), name: label, cat: live.id(&cat), epg: attr("tvg-id"), url: url.to_owned(), user_agent: ua, ..Default::default() });
                }
            }
        }
    }
    for show in &mut catalog.series {
        show.episodes.sort_by_key(|e| (e.season, e.num));
    }
    (catalog.channel_cats, catalog.movie_cats, catalog.series_cats) = (live.0, films.0, shows.0);
    if !recognized {
        return Err("Ce lien ne renvoie pas une playlist M3U.".into());
    }
    if catalog.channels.is_empty() && catalog.movies.is_empty() && catalog.series.is_empty() {
        return Err("Cette playlist ne contient aucun flux lisible.".into());
    }
    Ok(catalog)
}

// ---------------------------------------------------------------- XMLTV

/// Clé d'une chaîne dans le guide : identifiant XMLTV, sinon nom.
pub fn epg_key(channel: &Channel) -> String {
    if channel.epg.is_empty() { channel.key.clone() } else { channel.epg.to_lowercase() }
}

pub fn load_xmltv(agent: &ureq::Agent, url: &str, wanted: &HashSet<String>) -> Result<HashMap<String, Vec<Prog>>, String> {
    parse_xmltv(open(agent, url)?, wanted, now())
}

fn parse_xmltv(reader: Box<dyn BufRead>, wanted: &HashSet<String>, now: i64) -> Result<HashMap<String, Vec<Prog>>, String> {
    use quick_xml::events::{BytesStart, Event};
    let mut xml = quick_xml::Reader::from_reader(reader);
    let mut buf = Vec::new();
    let mut guide: HashMap<String, Vec<Prog>> = HashMap::new();
    // Identifiant XMLTV → clés de nos chaînes (l'identifiant lui-même, ou des noms).
    let mut keys: HashMap<String, HashSet<String>> = HashMap::new();
    let mut channel = String::new();
    let mut prog: Option<Prog> = None;
    let mut content = String::new();
    let attr = |e: &BytesStart, name: &str| {
        e.try_get_attribute(name).ok().flatten().and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.into_owned())).unwrap_or_default()
    };
    loop {
        buf.clear();
        // Un guide coupé en route reste utile : garder ce qui a été lu.
        let Ok(event) = xml.read_event_into(&mut buf) else { break };
        match event {
            Event::Start(e) => {
                content.clear();
                let name = e.name();
                let name: &str = name.as_ref();
                if name == "channel" {
                    channel = attr(&e, "id").to_lowercase();
                    if wanted.contains(&channel) {
                        keys.entry(channel.clone()).or_default().insert(channel.clone());
                    }
                } else if name == "programme" {
                    channel = attr(&e, "channel").to_lowercase();
                    prog = None;
                    if keys.contains_key(&channel) || wanted.contains(&channel) {
                        let start = xmltv_time(&attr(&e, "start"));
                        let end = xmltv_time(&attr(&e, "stop"));
                        if let (Some(start), Some(end)) = (start, end)
                            && end > now - 3600
                            && start < now + 36 * 3600
                        {
                            prog = Some(Prog { start, end, ..Default::default() });
                        }
                    }
                }
            }
            Event::Text(t) => content.push_str(&t.xml10_content()),
            Event::CData(t) => content.push_str(&t.xml10_content()),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => content.push(c),
                _ => content.push_str(quick_xml::escape::resolve_predefined_entity(&r.xml10_content()).unwrap_or("")),
            },
            Event::End(e) => {
                let name = e.name();
                let text = content.trim();
                match (AsRef::<str>::as_ref(&name), &mut prog) {
                    ("display-name", _) => {
                        let folded = fold(text);
                        if wanted.contains(&folded) {
                            keys.entry(channel.clone()).or_default().insert(folded);
                        }
                    }
                    ("title", Some(p)) if p.title.is_empty() => p.title = text.to_owned(),
                    ("desc", Some(p)) if p.desc.is_empty() => p.desc = text.to_owned(),
                    ("programme", _) => {
                        if let Some(p) = prog.take().filter(|p| !p.title.is_empty()) {
                            match keys.get(&channel) {
                                Some(names) => names.iter().for_each(|k| guide.entry(k.clone()).or_default().push(p.clone())),
                                None => guide.entry(channel.clone()).or_default().push(p),
                            }
                        }
                    }
                    _ => {}
                }
                content.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if guide.is_empty() && keys.is_empty() {
        return Err("Ce guide ne correspond à aucune chaîne.".into());
    }
    guide.values_mut().for_each(|list| list.sort_by_key(|p| p.start));
    Ok(guide)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m3u(s: &str) -> Result<Catalog, String> {
        parse_m3u(Box::new(std::io::Cursor::new(s.to_owned().into_bytes())))
    }

    #[test]
    fn listes_xtream_tolerantes() {
        let json = br#"[{"stream_id":"12.0","num":3,"name":"A","category_id":7},
            {"stream_id":null}, 5, {"name":"sans id"}, {"stream_id":13,"name":null,"category_id":"7","stream_icon":["","x"]}]"#;
        let list: Vec<RawStream> = parse_list(json).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].stream_id.as_str(), list[0].num.as_str(), list[0].category_id.as_str()), ("12", "3", "7"));
        assert_eq!(list[1].stream_icon, "x");
        assert!(parse_list::<RawStream>(b"{}").unwrap().is_empty());
        assert!(parse_list::<RawStream>(b"").unwrap().is_empty());
        assert!(parse_list::<RawStream>(b"<html>").is_err());
        assert_eq!(parse_list::<RawStream>(br#"{"0":{"series_id":4,"cover":"c"}}"#).unwrap()[0].stream_id, "4");
    }

    /// Forme courante des séries : la même date sous trois noms, deux dates d'ajout.
    #[test]
    fn serie_aux_champs_repetes() {
        let json = br#"[{"num":1,"name":"Serie","title":"Serie","year":"2021","stream_type":"series","series_id":77,"cover":"http://x/c.jpg",
            "releaseDate":"2021-05-04","release_date":"2021-05-04","added":"5","last_modified":"9","category_id":"3","category_ids":[3]}]"#;
        let list: Vec<RawStream> = parse_list(json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].stream_id.as_str(), list[0].year.as_str(), list[0].stream_icon.as_str()), ("77", "2021", "http://x/c.jpg"));
    }

    #[test]
    fn episodes_sous_trois_formes() {
        for json in [
            r#"{"2":[{"id":"9","episode_num":"1","title":"t","container_extension":"mkv"}]}"#,
            r#"[[{"id":9,"episode_num":1,"season":2,"title":"t","container_extension":"mkv"}]]"#,
            r#"[{"id":9.0,"episode_num":1,"season":"2","title":"t","container_extension":"mkv","info":[]}]"#,
        ] {
            let mut out = Vec::new();
            collect_episodes(&serde_json::from_str(json).unwrap(), 1, &mut out);
            assert_eq!(out, [Episode { id: "9".into(), season: 2, num: 1, title: "t".into(), ext: "mkv".into(), ..Default::default() }]);
        }
    }

    #[test]
    fn guide_xtream_en_base64_ou_brut() {
        let json = br#"{"epg_listings":[
            {"title":"TGUgam91cm5hbCDDqXTDqQ==","description":"QQ==","start_timestamp":"200","stop_timestamp":300},
            {"title":"Le journal !","description":"","start_timestamp":100,"stop_timestamp":"200"},
            {"title":"x","start_timestamp":0,"stop_timestamp":0}]}"#;
        let list = parse_short_epg(json);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].title.as_str(), list[1].title.as_str(), list[1].desc.as_str()), ("Le journal !", "Le journal été", "A"));
        assert!(parse_short_epg(b"{\"epg_listings\":{}}").is_empty());
    }

    #[test]
    fn m3u_trie_chaines_films_et_series() {
        let c = m3u("\u{feff}#EXTM3U url-tvg=\"http://g/epg.xml.gz,http://autre\"\r\n\
            #EXTINF:-1 tvg-id=\"a.fr\" tvg-logo=\"http://l/a,b.png\" group-title=\"Info, monde\",Chaîne A, la vraie\r\n\
            #EXTVLCOPT:http-user-agent=Special/1.0\r\nhttp://s/live/1.ts\r\n\
            #EXTINF:-1 group-title=\"Films\",Le Phare (2025)\nhttp://s/movie/u/p/2.mkv\n\
            #EXTINF:-1 group-title=\"Séries\",Le Port S01 E02\nhttp://s/series/u/p/4.mp4\n\
            #EXTINF:-1 group-title=\"Séries\",Le Port S01E01\nhttp://s/series/u/p/3.mp4\n\
            #EXTINF:-1,Piège\nfile:///C:/Windows/win.ini\n\
            #EXTINF:-1,Chaîne B\nhttp://s/b.m3u8|User-Agent=Autre%2F2\n").unwrap();
        assert_eq!(c.epg_url, "http://g/epg.xml.gz");
        assert_eq!(c.channels.len(), 2);
        let a = &c.channels[0];
        assert_eq!((a.name.as_str(), a.epg.as_str(), a.user_agent.as_str()), ("Chaîne A, la vraie", "a.fr", "Special/1.0"));
        assert_eq!(c.channel_cats[a.cat as usize], "Info, monde");
        assert_eq!((c.channels[1].url.as_str(), c.channels[1].user_agent.as_str(), c.channels[1].cat), ("http://s/b.m3u8", "Autre/2", NO_CAT));
        assert_eq!((c.movies[0].name.as_str(), c.movies[0].year.as_str(), c.movies[0].ext.as_str()), ("Le Phare", "2025", "mkv"));
        assert_eq!(c.series.len(), 1);
        assert_eq!(c.series[0].episodes.iter().map(|e| e.num).collect::<Vec<_>>(), [1, 2]);
        assert!(m3u("<html>erreur</html>").is_err());
        assert!(m3u("").is_err());
    }

    #[test]
    fn xmltv_par_identifiant_et_par_nom() {
        let xml = r#"<?xml version="1.0"?><tv>
            <channel id="A.fr"><display-name>Autre</display-name></channel>
            <channel id="zz"><display-name lang="fr">Chaîne &amp; B</display-name></channel>
            <programme start="19700101020000 +0100" stop="19700101030000 +0100" channel="A.fr"><title>L&apos;été &#233;</title><desc>d</desc></programme>
            <programme start="19700101000000 +0000" stop="19700101010000 +0000" channel="zz"><title>B</title></programme>
            <programme start="19700101000000 +0000" stop="19700101010000 +0000" channel="inconnue"><title>C</title></programme></tv>"#;
        let wanted = HashSet::from(["a.fr".to_owned(), "chaine & b".to_owned()]);
        let g = parse_xmltv(Box::new(std::io::Cursor::new(xml)), &wanted, 0).unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!(g["a.fr"], [Prog { start: 3600, end: 7200, title: "L'été é".into(), desc: "d".into() }]);
        assert_eq!(g["chaine & b"][0].title, "B");
    }

    #[test]
    fn liens_et_adresses() {
        let s = xtream_from_link("http://h.tv:8080/get.php?username=a%40b&password=p%26q&type=m3u_plus").unwrap();
        assert_eq!(s, Source::Xtream { server: "http://h.tv:8080".into(), user: "a@b".into(), pass: "p&q".into() });
        assert_eq!(stream_url(&s, "live", "5", "ts", ""), "http://h.tv:8080/live/a%40b/p%26q/5.ts");
        assert_eq!(stream_url(&s, "movie", "5", "", ""), "http://h.tv:8080/movie/a%40b/p%26q/5.mp4");
        assert!(xtream_from_link("http://h.tv/liste.m3u").is_none());
        assert_eq!(clean_server(" h.tv:80/ "), "http://h.tv:80");
        assert!(is_stream("HTTP://x") && !is_stream("file:///x") && !is_stream("C:\\x") && !is_stream("edl://x"));
    }

    #[test]
    fn titres_et_dates() {
        assert_eq!(split_year("Film (2024)"), ("Film".into(), "2024".into()));
        assert_eq!(split_year("Film - 1999"), ("Film".into(), "1999".into()));
        assert_eq!(split_year("2012"), ("2012".into(), "".into()));
        assert_eq!(split_year("Été 1942"), ("Été 1942".into(), "".into()));
        assert_eq!(split_episode("Été S1 - E12 VF"), Some(("Été".into(), 1, 12)));
        assert_eq!(split_episode("Mes5e6"), None);
        assert_eq!(fold("ÉTÉ Œuf"), "ete oeuf");
        assert_eq!(xmltv_time("20261226204500 +0100"), Some(1_798_314_300));
        assert_eq!(xmltv_time("20261226194500"), Some(1_798_314_300));
        for (ts, d) in [(43_200, "01/01/1970"), (1_709_208_000, "29/02/2024"), (1_798_714_800, "31/12/2026"), (1_798_801_200, "01/01/2027")] {
            assert_eq!(date(ts), d);
        }
    }
}
