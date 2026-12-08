//! Gli scenari: file TOML con le regole di un giro (quante sfere, quanto grandi, dove, come si muovono, come si fa il
//! punteggio). Quelli di aimpro stanno nella cartella `scenari/` del repo e finiscono dentro l'.exe
//! (`include_str!`); quelli di chi gioca si mettono in `%APPDATA%\aimpro\scenari\` e compaiono nel menu all'avvio.
//!
//! Il formato (versione `FORMATO`) è descritto nel `CLAUDE.md` del repo: playlist e aspetto ci si appoggiano.
//! Un file che non si legge, o con un valore fuori dai limiti, o con l'id di uno scenario già caricato, si salta con un
//! avviso nel menu: gli altri scenari restano.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Versione del formato dei file degli scenari.
pub const FORMATO: u32 = 1;
/// Il formato degli scenari a bersagli in metri (`motore = "kovaaks"`).
pub const FORMATO_KOVAAKS: u32 = 2;
/// Sfere in campo insieme, al massimo (il buffer della scheda video è grande così).
pub const MAX_SFERE: usize = 8;
/// I limiti dei parametri regolabili nel menu (dimensione e velocità dei bersagli, 1 = come dice lo scenario).
pub const LIMITI_PARAMETRO: (f64, f64) = (0.5, 2.0);

/// Gli scenari di aimpro, nell'ordine della libreria (per categoria). I nomi sono quelli degli scenari di KovaaK's
/// che fanno la stessa cosa (scelta di Carlo, 06/12/2026); le meccaniche sono di aimpro.
const DI_AIMPRO: [(&str, &str); 25] = [
    ("1wall6targets-te.toml", include_str!("../scenari/1wall6targets-te.toml")),
    ("1wall-6targets-small.toml", include_str!("../scenari/1wall-6targets-small.toml")),
    ("tile-frenzy.toml", include_str!("../scenari/tile-frenzy.toml")),
    ("wide-wall-3-targets.toml", include_str!("../scenari/wide-wall-3-targets.toml")),
    ("1wall2targets-smallflicks-60s.toml", include_str!("../scenari/1wall2targets-smallflicks-60s.toml")),
    ("reflex-flick-easy.toml", include_str!("../scenari/reflex-flick-easy.toml")),
    ("voxtargetswitch.toml", include_str!("../scenari/voxtargetswitch.toml")),
    ("pattargetswitch.toml", include_str!("../scenari/pattargetswitch.toml")),
    ("domiswitch.toml", include_str!("../scenari/domiswitch.toml")),
    ("tamtargetswitch-smooth-easy.toml", include_str!("../scenari/tamtargetswitch-smooth-easy.toml")),
    ("switching-spheres.toml", include_str!("../scenari/switching-spheres.toml")),
    ("1wall5targets-pasu.toml", include_str!("../scenari/1wall5targets-pasu.toml")),
    ("bounce-180.toml", include_str!("../scenari/bounce-180.toml")),
    ("floating-heads-timing-400.toml", include_str!("../scenari/floating-heads-timing-400.toml")),
    ("tamspeed-2bpes.toml", include_str!("../scenari/tamspeed-2bpes.toml")),
    ("clicking-dodgy.toml", include_str!("../scenari/clicking-dodgy.toml")),
    ("smoothbot.toml", include_str!("../scenari/smoothbot.toml")),
    ("thin-gauntlet.toml", include_str!("../scenari/thin-gauntlet.toml")),
    ("smoothsphere.toml", include_str!("../scenari/smoothsphere.toml")),
    ("close-long-strafes.toml", include_str!("../scenari/close-long-strafes.toml")),
    ("close-fast-strafes-invincible.toml", include_str!("../scenari/close-fast-strafes-invincible.toml")),
    ("midrange-long-strafes.toml", include_str!("../scenari/midrange-long-strafes.toml")),
    ("whisphere.toml", include_str!("../scenari/whisphere.toml")),
    ("air.toml", include_str!("../scenari/air.toml")),
    ("ground-plaza.toml", include_str!("../scenari/ground-plaza.toml")),
];

/// Gli scenari dei test: quelli di prima della libreria coi nomi di KovaaK's, con regole note.
#[cfg(test)]
const DI_PROVA: [(&str, &str); 9] = [
    ("scatto.toml", include_str!("../scenari/prove/scatto.toml")),
    ("terna.toml", include_str!("../scenari/prove/terna.toml")),
    ("deriva.toml", include_str!("../scenari/prove/deriva.toml")),
    ("filo.toml", include_str!("../scenari/prove/filo.toml")),
    ("guizzo.toml", include_str!("../scenari/prove/guizzo.toml")),
    ("sciame.toml", include_str!("../scenari/prove/sciame.toml")),
    ("stormo.toml", include_str!("../scenari/prove/stormo.toml")),
    ("binario.toml", include_str!("../scenari/prove/binario.toml")),
    ("riflesso.toml", include_str!("../scenari/prove/riflesso.toml")),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Punteggio {
    /// I colpi: ogni sfera colpita conta uno, ogni clic a vuoto è un errore.
    Colpi,
    /// La percentuale del tempo del giro con il mirino sulla sfera e il tasto sinistro premuto.
    Tracking,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TipoMovimento {
    Fermo,
    /// In linea retta, con rimbalzo ai bordi della zona.
    Lineare,
    /// Come lineare, ma cambia direzione all'improvviso a intervalli a caso.
    Casuale,
}

/// La stanza del giro: una scatola vista da dentro, in metri. L'occhio sta a `occhio` dal pavimento, in mezzo fra
/// le pareti di destra e di sinistra; la parete di fronte è a `profondita`, quella dietro a `dietro`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stanza {
    pub larghezza: f64,
    pub altezza: f64,
    pub profondita: f64,
    pub dietro: f64,
    pub occhio: f64,
    /// Dove sta il centro della stanza rispetto all'occhio, verso destra (0 = in mezzo; le mappe di KovaaK's hanno
    /// il giocatore anche fuori centro).
    pub lato: f64,
}

impl Stanza {
    /// La stanza di sempre, bassa e larga, con l'occhio all'altezza di una persona in piedi.
    pub const STANDARD: Stanza =
        Stanza { larghezza: 36.0, altezza: 10.0, profondita: 18.0, dietro: 18.0, occhio: 1.7, lato: 0.0 };

    /// Dove sta l'occhio, nelle coordinate del mondo (pavimento a y = 0, davanti verso -z).
    pub fn occhio_mondo(&self) -> glam::DVec3 {
        glam::DVec3::new(0.0, self.occhio, 0.0)
    }
}

/// Le regole di uno scenario, già convertite in radianti e millisecondi: si copiano nel giro senza allocare.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Regole {
    pub durata_ms: f64,
    pub punteggio: Punteggio,
    pub sfere: usize,
    pub raggio: f64,
    pub distanza: f64,
    pub distanza_minima: f64,
    pub imbardata_max: f64,
    pub beccheggio_min: f64,
    pub beccheggio_max: f64,
    pub movimento: TipoMovimento,
    /// Radianti al secondo.
    pub velocita: f64,
    pub cambio_min_ms: f64,
    pub cambio_max_ms: f64,
    /// Dopo un colpo la sfera nuova compare dopo un'attesa a caso fra questi due (0 = subito): la reazione.
    pub ritardo_min_ms: f64,
    pub ritardo_max_ms: f64,
    /// Colpi della raffica per abbattere una sfera; 1 = basta un clic (e niente raffica).
    pub vita: u32,
    pub stanza: Stanza,
    /// Le sfere nascono sulla parete di fronte, appoggiate (come nei "1wall" di KovaaK's): ognuna alla sua distanza.
    /// Altrimenti tutte a `distanza` dall'occhio.
    pub sulla_parete: bool,
    /// Gli scenari a bersagli in metri (`motore = "kovaaks"`): se c'è, i campi delle sfere qui sopra non contano.
    pub kovaaks: Option<crate::kovaaks::Kovaaks>,
}

impl Regole {
    pub fn tracking(&self) -> bool {
        self.punteggio == Punteggio::Tracking
    }

    /// Col tasto tenuto giù si spara a raffica: nel tracking e coi bersagli che hanno vita.
    pub fn raffica(&self) -> bool {
        if let Some(k) = &self.kovaaks {
            return k.arma.automatica;
        }
        self.tracking() || self.vita > 1
    }

    /// Le regole con i parametri del menu: raggio e velocità moltiplicati.
    pub fn con(mut self, p: Parametri) -> Self {
        self.raggio *= p.dimensione;
        self.velocita *= p.velocita;
        self
    }

    /// Metri dall'occhio al centro di una sfera nella direzione `d`: sempre `distanza`, o sulla parete un raggio
    /// davanti alla parete di fronte (anche mentre la sfera si muove: resta appoggiata).
    pub fn distanza_lungo(&self, d: glam::DVec3) -> f64 {
        if self.sulla_parete { (self.stanza.profondita - self.raggio) / -d.z } else { self.distanza }
    }

    /// Il valore per lo shader (`altro.z` di una sfera): la distanza o, per le sfere sulla parete, meno la distanza
    /// della parete (meno il raggio), che lo shader divide per il coseno dell'angolo dal davanti, come
    /// `distanza_lungo`.
    pub fn distanza_shader(&self) -> f64 {
        if self.sulla_parete { -(self.stanza.profondita - self.raggio) } else { self.distanza }
    }

    /// I parametri che contano davvero per questo scenario: con le sfere ferme la velocità non cambia niente, quindi
    /// vale come standard (e il giro può fare record).
    pub fn parametri_che_valgono(&self, p: Parametri) -> Parametri {
        // Gli scenari di KovaaK's si giocano come sono: dimensione e velocità non li toccano, il giro resta
        // standard.
        if self.kovaaks.is_some() {
            return Parametri::STANDARD;
        }
        if self.movimento == TipoMovimento::Fermo { Parametri { velocita: 1.0, ..p } } else { p }
    }
}

/// I parametri regolabili nel menu, uguali per tutti gli scenari: 1 = come dice lo scenario.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parametri {
    pub dimensione: f64,
    pub velocita: f64,
}

impl Parametri {
    pub const STANDARD: Parametri = Parametri { dimensione: 1.0, velocita: 1.0 };

    /// Con parametri diversi dallo standard il giro si salva ma non fa record.
    pub fn standard(&self) -> bool {
        (self.dimensione - 1.0).abs() < 1e-9 && (self.velocita - 1.0).abs() < 1e-9
    }

    /// Dentro i limiti e arrotondati al centesimo (i valori del menu vanno a passi di 5%).
    pub fn normalizzati(self) -> Self {
        let n = |v: f64| {
            if v.is_finite() {
                ((v * 100.0).round() / 100.0).clamp(LIMITI_PARAMETRO.0, LIMITI_PARAMETRO.1)
            } else {
                1.0
            }
        };
        Parametri { dimensione: n(self.dimensione), velocita: n(self.velocita) }
    }
}

impl Default for Parametri {
    fn default() -> Self {
        Parametri::STANDARD
    }
}

/// Le categorie della libreria, nell'ordine in cui si mostrano: i nomi sono quelli di KovaaK's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// I nomi di prima (fino al 06/12/2026) restano validi nei file di chi gioca.
#[serde(rename_all = "kebab-case")]
pub enum Categoria {
    #[serde(alias = "fermi", alias = "precisione")]
    StaticClicking,
    #[serde(alias = "cambio")]
    TargetSwitching,
    #[serde(alias = "movimento")]
    DynamicClicking,
    #[serde(alias = "tracking")]
    SmoothTracking,
    ReactiveTracking,
}

impl Categoria {
    pub const TUTTE: [Categoria; 5] = [
        Categoria::StaticClicking,
        Categoria::TargetSwitching,
        Categoria::DynamicClicking,
        Categoria::SmoothTracking,
        Categoria::ReactiveTracking,
    ];

    pub fn nome(self) -> &'static str {
        match self {
            Categoria::StaticClicking => "Static Clicking",
            Categoria::TargetSwitching => "Target Switching",
            Categoria::DynamicClicking => "Dynamic Clicking",
            Categoria::SmoothTracking => "Smooth Tracking",
            Categoria::ReactiveTracking => "Reactive Tracking",
        }
    }

    /// La categoria di un file che non la dice, dalle sue regole.
    fn da_regole(r: &Regole) -> Self {
        if r.tracking() {
            if r.movimento == TipoMovimento::Casuale {
                Categoria::ReactiveTracking
            } else {
                Categoria::SmoothTracking
            }
        } else if r.sfere > 1 && r.vita > 1 {
            Categoria::TargetSwitching
        } else if r.movimento != TipoMovimento::Fermo {
            Categoria::DynamicClicking
        } else {
            Categoria::StaticClicking
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficolta {
    Facile,
    #[default]
    Media,
    Difficile,
    Estrema,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    pub id: String,
    pub nome: String,
    pub descrizione: String,
    pub categoria: Categoria,
    pub difficolta: Difficolta,
    pub regole: Regole,
    /// Il file da cui viene (`None` per quelli di aimpro).
    pub file: Option<PathBuf>,
}

impl Scenario {
    /// Convertito da KovaaK's: viene dalla sottocartella `kovaaks`, dove `aimpro --converti` mette i file.
    pub fn di_kovaaks(&self) -> bool {
        self.file
            .as_deref()
            .and_then(|f| f.parent())
            .and_then(|c| c.file_name())
            .is_some_and(|n| n.eq_ignore_ascii_case("kovaaks"))
    }
}

// ------------------------------------------------------------------ il file

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    formato: u32,
    id: String,
    nome: String,
    #[serde(default)]
    descrizione: String,
    #[serde(default)]
    categoria: Option<Categoria>,
    #[serde(default)]
    difficolta: Difficolta,
    #[serde(default = "trenta")]
    durata_s: f64,
    punteggio: Punteggio,
    bersagli: FileBersagli,
    zona: FileZona,
    #[serde(default)]
    movimento: FileMovimento,
    #[serde(default)]
    stanza: Option<FileStanza>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileStanza {
    larghezza: f64,
    altezza: f64,
    profondita: f64,
    #[serde(default = "un_metro")]
    dietro: f64,
    occhio: f64,
    /// Il centro della stanza a destra dell'occhio (0 se manca).
    #[serde(default)]
    lato: f64,
}

impl FileStanza {
    /// La stanza, con lati fino a `largo` e altezza fino a `alto` metri.
    fn valida(&self, largo: f64, alto: f64) -> Result<Stanza, String> {
        let s = self;
        fra("stanza.larghezza", s.larghezza, 4.0, largo)?;
        fra("stanza.altezza", s.altezza, 3.0, alto)?;
        fra("stanza.profondita", s.profondita, 3.0, largo)?;
        fra("stanza.dietro", s.dietro, 0.3, largo)?;
        fra("stanza.occhio", s.occhio, 0.5, s.altezza - 0.5)?;
        fra("stanza.lato", s.lato, -(s.larghezza / 2.0 - 0.2), s.larghezza / 2.0 - 0.2)?;
        Ok(Stanza {
            larghezza: s.larghezza,
            altezza: s.altezza,
            profondita: s.profondita,
            dietro: s.dietro,
            occhio: s.occhio,
            lato: s.lato,
        })
    }
}

/// Il primo sguardo a un file: quale motore usa.
#[derive(Deserialize)]
struct Testa {
    #[serde(default)]
    motore: String,
}

/// Un file a bersagli in metri (`motore = "kovaaks"`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileKovaaks {
    formato: u32,
    #[allow(dead_code)]
    motore: String,
    id: String,
    nome: String,
    #[serde(default)]
    descrizione: String,
    /// Da dove viene (il nome e l'autore dello scenario di KovaaK's).
    #[serde(default)]
    fonte: String,
    categoria: Categoria,
    #[serde(default)]
    difficolta: Difficolta,
    #[serde(default = "sessanta")]
    durata_s: f64,
    stanza: FileStanza,
    arma: crate::kovaaks::FileArma,
    punti: crate::kovaaks::FilePunti,
    #[serde(default)]
    giro: crate::kovaaks::FileGiro,
    comparsa: crate::kovaaks::FileComparsa,
    profilo: Vec<crate::kovaaks::FileProfilo>,
}

fn sessanta() -> f64 {
    60.0
}

/// Il messaggio di un errore di TOML, con la riga.
fn errore_toml(testo: &str, e: toml::de::Error) -> String {
    let m = e.message().trim().to_string();
    match e.span() {
        Some(s) => format!(
            "riga {}: {m}",
            testo.as_bytes()[..s.start.min(testo.len())].iter().filter(|b| **b == b'\n').count() + 1
        ),
        None => m,
    }
}

fn leggi_kovaaks(testo: &str) -> Result<Scenario, String> {
    let f: FileKovaaks = toml::from_str(testo).map_err(|e| errore_toml(testo, e))?;
    if f.formato != FORMATO_KOVAAKS {
        return Err(format!("formato {} (gli scenari kovaaks sono al formato {FORMATO_KOVAAKS})", f.formato));
    }
    let id = f.id.trim();
    if id.is_empty()
        || id.len() > 100
        || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("id vuoto o con caratteri diversi da lettere, cifre, - e _ (al più 100)".into());
    }
    let nome = f.nome.trim();
    if nome.is_empty() || nome.chars().count() > 100 {
        return Err("nome vuoto o più lungo di 100 caratteri".into());
    }
    if f.descrizione.chars().count() > 400 || f.fonte.chars().count() > 200 {
        return Err("descrizione più lunga di 400 caratteri o fonte più lunga di 200".into());
    }
    fra("durata_s", f.durata_s, 5.0, 300.0)?;
    let stanza = f.stanza.valida(200.0, 100.0)?;
    let k = crate::kovaaks::File {
        arma: f.arma,
        punti: f.punti,
        giro: f.giro,
        comparsa: f.comparsa,
        profili: f.profilo,
    }
    .valida()?;
    let regole = Regole {
        durata_ms: f.durata_s * 1000.0,
        punteggio: if k.tracking() { Punteggio::Tracking } else { Punteggio::Colpi },
        sfere: 1,
        raggio: 0.3,
        distanza: 10.0,
        distanza_minima: 0.0,
        imbardata_max: 0.0,
        beccheggio_min: 0.0,
        beccheggio_max: 0.0,
        movimento: TipoMovimento::Fermo,
        velocita: 0.0,
        cambio_min_ms: 1000.0,
        cambio_max_ms: 1000.0,
        ritardo_min_ms: 0.0,
        ritardo_max_ms: 0.0,
        vita: 1,
        stanza,
        sulla_parete: false,
        kovaaks: Some(k),
    };
    Ok(Scenario {
        id: id.to_string(),
        nome: nome.to_string(),
        descrizione: f.descrizione.trim().to_string(),
        categoria: f.categoria,
        difficolta: f.difficolta,
        regole,
        file: None,
    })
}

fn un_metro() -> f64 {
    1.0
}

fn trenta() -> f64 {
    30.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileBersagli {
    #[serde(default = "uno")]
    numero: u32,
    raggio: f64,
    #[serde(default = "dodici")]
    distanza: f64,
    #[serde(default)]
    distanza_minima_gradi: f64,
    #[serde(default)]
    ritardo_min_ms: f64,
    #[serde(default)]
    ritardo_max_ms: f64,
    #[serde(default = "uno")]
    vita: u32,
    #[serde(default)]
    sulla_parete: bool,
}

fn uno() -> u32 {
    1
}

fn dodici() -> f64 {
    12.0
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileZona {
    imbardata_gradi: f64,
    beccheggio_min_gradi: f64,
    beccheggio_max_gradi: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileMovimento {
    tipo: TipoMovimento,
    #[serde(default)]
    velocita_gradi_s: f64,
    #[serde(default)]
    cambio_min_ms: f64,
    #[serde(default)]
    cambio_max_ms: f64,
}

impl Default for FileMovimento {
    fn default() -> Self {
        FileMovimento {
            tipo: TipoMovimento::Fermo,
            velocita_gradi_s: 0.0,
            cambio_min_ms: 0.0,
            cambio_max_ms: 0.0,
        }
    }
}

/// Controlla che `v` sia un numero fra `min` e `max`.
fn fra(nome: &str, v: f64, min: f64, max: f64) -> Result<(), String> {
    if v.is_finite() && (min..=max).contains(&v) {
        Ok(())
    } else {
        Err(format!("{nome} = {v} fuori dai limiti ({min} - {max})"))
    }
}

/// Legge un file di scenario. L'errore dice cosa non va, in una riga.
pub fn leggi(testo: &str) -> Result<Scenario, String> {
    let testa: Testa = toml::from_str(testo).map_err(|e| errore_toml(testo, e))?;
    match testa.motore.as_str() {
        "" | "sfere" => {}
        "kovaaks" => return leggi_kovaaks(testo),
        m => return Err(format!("motore = \"{m}\" sconosciuto (sfere o kovaaks)")),
    }
    let f: File = toml::from_str(testo).map_err(|e| errore_toml(testo, e))?;
    if f.formato == 0 || f.formato > FORMATO {
        return Err(format!("formato {} (questo aimpro legge fino al {FORMATO})", f.formato));
    }
    let id = f.id.trim();
    if id.is_empty()
        || id.len() > 40
        || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("id vuoto o con caratteri diversi da lettere, cifre, - e _ (al più 40)".into());
    }
    let nome = f.nome.trim();
    if nome.is_empty() || nome.chars().count() > 40 {
        return Err("nome vuoto o più lungo di 40 caratteri".into());
    }
    if f.descrizione.chars().count() > 200 {
        return Err("descrizione più lunga di 200 caratteri".into());
    }
    fra("durata_s", f.durata_s, 5.0, 300.0)?;
    if !(1..=MAX_SFERE as u32).contains(&f.bersagli.numero) {
        return Err(format!("bersagli.numero = {} fuori dai limiti (1 - {MAX_SFERE})", f.bersagli.numero));
    }
    fra("bersagli.raggio", f.bersagli.raggio, 0.05, 2.0)?;
    fra("bersagli.distanza", f.bersagli.distanza, 3.0, 16.0)?;
    let stanza = match &f.stanza {
        None => Stanza::STANDARD,
        Some(s) => s.valida(60.0, 40.0)?,
    };
    // Sulla parete la distanza vera è quella della parete; altrimenti quella scritta, che deve stare nella stanza.
    let lontano = if f.bersagli.sulla_parete { stanza.profondita } else { f.bersagli.distanza };
    // Solo coi file che hanno la loro stanza: quelli di prima, nella stanza di sempre, si leggono come prima.
    if f.stanza.is_some()
        && !f.bersagli.sulla_parete
        && f.bersagli.distanza + f.bersagli.raggio * LIMITI_PARAMETRO.1 > stanza.profondita
    {
        return Err(format!(
            "bersagli.distanza = {} oltre la parete di fronte (stanza.profondita = {})",
            f.bersagli.distanza, stanza.profondita
        ));
    }
    // Anche con la dimensione al massimo la sfera resta piccola rispetto alla distanza: l'occhio non le entra dentro.
    if f.bersagli.raggio * LIMITI_PARAMETRO.1 > lontano / 4.0 {
        return Err(format!(
            "bersagli.raggio = {} troppo grande per distanza = {lontano}: al più un ottavo della distanza",
            f.bersagli.raggio
        ));
    }
    fra("bersagli.distanza_minima_gradi", f.bersagli.distanza_minima_gradi, 0.0, 40.0)?;
    fra("bersagli.ritardo_min_ms", f.bersagli.ritardo_min_ms, 0.0, 10_000.0)?;
    fra("bersagli.ritardo_max_ms", f.bersagli.ritardo_max_ms, f.bersagli.ritardo_min_ms, 10_000.0)?;
    if !(1..=60).contains(&f.bersagli.vita) {
        return Err(format!("bersagli.vita = {} fuori dai limiti (1 - 60)", f.bersagli.vita));
    }
    if f.punteggio == Punteggio::Tracking && f.bersagli.vita > 1 {
        return Err(
            "bersagli.vita vale solo negli scenari a colpi: nel tracking la sfera non si abbatte".into()
        );
    }
    fra("zona.imbardata_gradi", f.zona.imbardata_gradi, 0.0, 80.0)?;
    fra("zona.beccheggio_min_gradi", f.zona.beccheggio_min_gradi, -45.0, 45.0)?;
    fra("zona.beccheggio_max_gradi", f.zona.beccheggio_max_gradi, f.zona.beccheggio_min_gradi, 45.0)?;
    if f.bersagli.sulla_parete {
        // La zona, portata sulla parete, deve starci dentro con le sfere intere (anche al 200%).
        let d = stanza.profondita;
        let r = f.bersagli.raggio * LIMITI_PARAMETRO.1;
        let lato = d * f.zona.imbardata_gradi.to_radians().tan() + r;
        // Una sfera che si muove può arrivare nell'angolo della zona (imbardata e beccheggio massimi insieme): lì,
        // appoggiata alla parete, sta più in alto o più in basso di 1/cos(imbardata). Ferma nasce dentro il rettangolo.
        let angolo = if f.movimento.tipo == TipoMovimento::Fermo {
            1.0
        } else {
            f.zona.imbardata_gradi.to_radians().cos()
        };
        let su = stanza.occhio + d * f.zona.beccheggio_max_gradi.to_radians().tan() / angolo + r;
        let giu = stanza.occhio + d * f.zona.beccheggio_min_gradi.to_radians().tan() / angolo - r;
        if lato > stanza.larghezza / 2.0 || su > stanza.altezza || giu < 0.0 {
            return Err("la zona, sulla parete, esce dalla stanza: stringila o allarga la stanza".into());
        }
    }
    let m = &f.movimento;
    match m.tipo {
        TipoMovimento::Fermo => {}
        TipoMovimento::Lineare => fra("movimento.velocita_gradi_s", m.velocita_gradi_s, 0.0, 180.0)?,
        TipoMovimento::Casuale => {
            fra("movimento.velocita_gradi_s", m.velocita_gradi_s, 0.0, 180.0)?;
            fra("movimento.cambio_min_ms", m.cambio_min_ms, 50.0, 10_000.0)?;
            fra("movimento.cambio_max_ms", m.cambio_max_ms, m.cambio_min_ms, 10_000.0)?;
        }
    }
    let r = f64::to_radians;
    let regole = Regole {
        durata_ms: f.durata_s * 1000.0,
        punteggio: f.punteggio,
        sfere: f.bersagli.numero as usize,
        raggio: f.bersagli.raggio,
        distanza: f.bersagli.distanza,
        distanza_minima: r(f.bersagli.distanza_minima_gradi),
        imbardata_max: r(f.zona.imbardata_gradi),
        beccheggio_min: r(f.zona.beccheggio_min_gradi),
        beccheggio_max: r(f.zona.beccheggio_max_gradi),
        movimento: m.tipo,
        velocita: if m.tipo == TipoMovimento::Fermo { 0.0 } else { r(m.velocita_gradi_s) },
        cambio_min_ms: m.cambio_min_ms,
        cambio_max_ms: m.cambio_max_ms,
        ritardo_min_ms: f.bersagli.ritardo_min_ms,
        ritardo_max_ms: f.bersagli.ritardo_max_ms,
        vita: f.bersagli.vita,
        stanza,
        sulla_parete: f.bersagli.sulla_parete,
        kovaaks: None,
    };
    Ok(Scenario {
        id: id.to_string(),
        nome: nome.to_string(),
        descrizione: f.descrizione.trim().to_string(),
        categoria: f.categoria.unwrap_or_else(|| Categoria::da_regole(&regole)),
        difficolta: f.difficolta,
        regole,
        file: None,
    })
}

/// Gli scenari dei test (`scenari/prove/`), con le regole di prima.
#[cfg(test)]
pub fn di_prova() -> Vec<Scenario> {
    DI_PROVA
        .iter()
        .map(|(nome, testo)| leggi(testo).unwrap_or_else(|e| panic!("scenario di prova {nome}: {e}")))
        .collect()
}

/// Gli scenari di aimpro, dentro l'.exe.
pub fn di_aimpro() -> Vec<Scenario> {
    DI_AIMPRO
        .iter()
        .map(|(nome, testo)| leggi(testo).unwrap_or_else(|e| panic!("scenario di aimpro {nome}: {e}")))
        .collect()
}

/// Gli scenari del banco: quelli di aimpro e quello di prova a bersagli in metri (`scenari\prove`), così il banco
/// misura anche il motore dei corpi senza dipendere dai file di chi gioca.
pub fn del_banco() -> Vec<Scenario> {
    let mut s = di_aimpro();
    s.push(
        leggi(include_str!("../scenari/prove/kovaaks-smoothbot.toml"))
            .expect("scenario di prova a bersagli in metri"),
    );
    s
}

/// `%APPDATA%\aimpro\scenari`, accanto alle impostazioni.
pub fn cartella_predefinita() -> PathBuf {
    let config = crate::config::percorso_predefinito();
    config.parent().map_or_else(|| PathBuf::from("scenari"), |p| p.join("scenari"))
}

/// Quanti file di scenario si leggono al più (i 1000 più giocati di KovaaK's e quelli di Voltaic ci stanno).
const MAX_FILE: usize = 3000;

/// Gli scenari di aimpro e poi quelli della cartella (in ordine di nome del file), con un avviso per ogni file
/// saltato. Una cartella che non c'è non è un errore.
pub fn carica(cartella: &Path) -> (Vec<Scenario>, Vec<String>) {
    let mut scenari = di_aimpro();
    let mut avvisi = Vec::new();
    // La cartella degli scenari e la sua sottocartella `kovaaks`, dove `aimpro --converti` mette quelli convertiti.
    let mut file: Vec<PathBuf> = [cartella.to_path_buf(), cartella.join("kovaaks")]
        .iter()
        .filter_map(|c| std::fs::read_dir(c).ok())
        .flat_map(|voci| voci.flatten().map(|v| v.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")))
        .collect();
    file.sort();
    if file.len() > MAX_FILE {
        avvisi.push(format!("{} scenari nella cartella: letti i primi {MAX_FILE}", file.len()));
    }
    for p in file.into_iter().take(MAX_FILE) {
        let nome = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let letto = std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| leggi(&t));
        match letto {
            Ok(s) if scenari.iter().any(|x| x.id == s.id) => {
                avvisi.push(format!("scenario {nome} saltato: l'id \"{}\" c'è già", s.id));
            }
            Ok(mut s) => {
                s.file = Some(p);
                scenari.push(s);
            }
            Err(e) => avvisi.push(format!("scenario {nome} saltato: {e}")),
        }
    }
    (scenari, avvisi)
}

#[cfg(test)]
mod test {

    #[test]
    fn quelli_della_sottocartella_kovaaks_sono_di_kovaaks() {
        let mut s = di_aimpro().remove(0);
        assert!(!s.di_kovaaks());
        s.file = Some(PathBuf::from("C:/x/scenari/mio.toml"));
        assert!(!s.di_kovaaks());
        s.file = Some(PathBuf::from("C:/x/scenari/kovaaks/k-smoothbot.toml"));
        assert!(s.di_kovaaks());
    }

    #[test]
    fn uno_scenario_kovaaks_si_legge_e_si_controlla() {
        let testo = include_str!("../scenari/prove/kovaaks-smoothbot.toml");
        let s = leggi(testo).unwrap();
        let k = s.regole.kovaaks.unwrap();
        assert_eq!((k.n_profili, k.n_corpi), (1, 1));
        assert!(k.tracking());
        assert_eq!(s.regole.punteggio, Punteggio::Tracking);
        assert_eq!(s.regole.durata_ms, 60_000.0);
        assert_eq!(k.profili[0].sagoma.forma, crate::bersagli::Forma::Cilindro);
        assert!(k.arma.automatica);
        // Un valore fuori dai limiti, un campo sconosciuto e un motore sconosciuto si rifiutano.
        assert!(
            leggi(&testo.replace("velocita = 6.5", "velocita = 600.0")).unwrap_err().contains("velocita")
        );
        assert!(
            leggi(&testo.replace(
                "[giro]",
                "[giro]
volo = true"
            ))
            .is_err()
        );
        assert!(leggi(&testo.replace("motore = \"kovaaks\"", "motore = \"razzi\"")).is_err());
        // Senza punti né rettangolo di comparsa non si gioca.
        assert!(leggi(&testo.replace("punti = [[0.0, 0.0, -12.0]]", "")).unwrap_err().contains("comparsa"));
    }

    use super::*;

    fn cartella_di_prova(nome: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aimpro-test-scenari-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const MIO: &str = r#"
formato = 1
id = "mio"
nome = "Il mio"
punteggio = "colpi"
[bersagli]
numero = 2
raggio = 0.5
[zona]
imbardata_gradi = 20
beccheggio_min_gradi = 0
beccheggio_max_gradi = 10
"#;

    #[test]
    fn le_categorie_di_prima_valgono_ancora() {
        #[derive(serde::Deserialize)]
        struct C {
            c: Categoria,
        }
        let leggi = |s: &str| toml::from_str::<C>(&format!("c = \"{s}\"")).unwrap().c;
        assert_eq!(leggi("fermi"), Categoria::StaticClicking);
        assert_eq!(leggi("precisione"), Categoria::StaticClicking);
        assert_eq!(leggi("cambio"), Categoria::TargetSwitching);
        assert_eq!(leggi("movimento"), Categoria::DynamicClicking);
        assert_eq!(leggi("tracking"), Categoria::SmoothTracking);
        assert_eq!(leggi("reactive-tracking"), Categoria::ReactiveTracking);
    }

    #[test]
    fn la_libreria_ha_25_scenari_nelle_5_categorie_di_kovaaks() {
        let s = di_aimpro();
        assert_eq!(s.len(), 25);
        for (c, quanti) in Categoria::TUTTE.iter().zip([6, 5, 5, 4, 5]) {
            let n = s.iter().filter(|x| x.categoria == *c).count();
            assert_eq!(n, quanti, "{c:?}");
        }
        // In ordine di categoria, prima Static Clicking; id e nomi tutti diversi.
        assert_eq!(s[0].categoria, Categoria::StaticClicking);
        // Lo standard di Carlo (22/11/2026): tutti da 30 secondi.
        assert!(s.iter().all(|x| x.regole.durata_ms == 30_000.0), "durata");
        let cat: Vec<usize> =
            s.iter().map(|x| Categoria::TUTTE.iter().position(|c| *c == x.categoria).unwrap()).collect();
        assert!(cat.windows(2).all(|w| w[0] <= w[1]), "{cat:?}");
        let mut id: Vec<&str> = s.iter().map(|x| x.id.as_str()).collect();
        let mut nomi: Vec<&str> = s.iter().map(|x| x.nome.as_str()).collect();
        id.sort();
        id.dedup();
        nomi.sort();
        nomi.dedup();
        assert_eq!((id.len(), nomi.len()), (25, 25));
        for nome in [
            "1wall6targets TE",
            "Tile Frenzy",
            "voxTargetSwitch",
            "1wall5targets_pasu",
            "SmoothBot",
            "Whisphere",
        ] {
            assert!(s.iter().any(|x| x.nome == nome), "manca {nome}");
        }
        // Il tracking sta nelle due categorie di tracking; il Target Switching ha bersagli con vita.
        for x in &s {
            let tracking = matches!(x.categoria, Categoria::SmoothTracking | Categoria::ReactiveTracking);
            assert_eq!(x.regole.tracking(), tracking, "{}", x.nome);
            assert_eq!(x.regole.vita > 1, x.categoria == Categoria::TargetSwitching, "{}", x.nome);
            assert!(!x.descrizione.is_empty() && x.file.is_none());
        }
        assert!(
            s.iter()
                .filter(|x| x.categoria == Categoria::StaticClicking)
                .all(|x| x.regole.movimento == TipoMovimento::Fermo)
        );
    }

    /// Due scenari della stessa categoria sono "simili" se hanno lo stesso numero di sfere, la stessa vita, lo stesso
    /// moto e raggio, velocità, zona, distanza e cambi di direzione quasi uguali: la libreria non ne deve avere.
    #[test]
    fn nella_libreria_non_ci_sono_due_scenari_quasi_uguali() {
        let s = di_aimpro();
        let vicini = |a: f64, b: f64| (a - b).abs() <= 0.25 * a.abs().max(b.abs()).max(1e-9);
        for (i, a) in s.iter().enumerate() {
            for b in &s[i + 1..] {
                let (x, y) = (a.regole, b.regole);
                let simili = a.categoria == b.categoria
                    && x.sfere == y.sfere
                    && x.movimento == y.movimento
                    && x.vita == y.vita
                    && vicini(x.raggio, y.raggio)
                    && vicini(x.velocita, y.velocita)
                    && vicini(x.imbardata_max, y.imbardata_max)
                    && vicini(x.beccheggio_max - x.beccheggio_min, y.beccheggio_max - y.beccheggio_min)
                    && (x.beccheggio_max + x.beccheggio_min - y.beccheggio_max - y.beccheggio_min).abs()
                        < 0.1
                    && vicini(x.distanza, y.distanza)
                    && vicini(x.cambio_max_ms, y.cambio_max_ms)
                    && vicini(x.ritardo_max_ms, y.ritardo_max_ms);
                assert!(!simili, "{} e {} sono quasi uguali", a.nome, b.nome);
            }
        }
    }

    #[test]
    fn gli_scenari_di_prova_hanno_le_regole_di_prima() {
        let s = di_prova();
        let r = |id: &str| s.iter().find(|s| s.id == id).unwrap().regole;
        let (scatto, deriva, filo, guizzo, terna, sciame) =
            (r("scatto"), r("deriva"), r("filo"), r("guizzo"), r("terna"), r("sciame"));
        let g = f64::to_radians;
        assert_eq!(
            (scatto.sfere, scatto.raggio, scatto.distanza, scatto.movimento),
            (1, 0.4, 12.0, TipoMovimento::Fermo)
        );
        assert_eq!(
            (scatto.imbardata_max, scatto.beccheggio_min, scatto.beccheggio_max),
            (g(40.0), g(-10.0), g(20.0))
        );
        assert_eq!((deriva.sfere, deriva.movimento), (1, TipoMovimento::Lineare));
        assert!(deriva.velocita > 0.0 && deriva.velocita < filo.velocita);
        assert_eq!((filo.punteggio, filo.movimento), (Punteggio::Tracking, TipoMovimento::Lineare));
        assert_eq!((guizzo.punteggio, guizzo.movimento), (Punteggio::Tracking, TipoMovimento::Casuale));
        assert_eq!((terna.sfere, terna.movimento), (3, TipoMovimento::Fermo));
        assert_eq!(sciame.sfere, 3);
        assert!(s.iter().all(|s| s.regole.durata_ms == 30_000.0 && s.regole.vita == 1));
    }

    #[test]
    fn la_vita_vale_solo_negli_scenari_a_colpi() {
        let t = MIO.replace("raggio = 0.5", "raggio = 0.5\nvita = 5");
        assert_eq!(leggi(&t).unwrap().regole.vita, 5);
        assert!(leggi(&t).unwrap().regole.raffica());
        assert_eq!(leggi(&t).unwrap().categoria, Categoria::TargetSwitching, "due sfere con vita");
        assert!(leggi(&MIO.replace("raggio = 0.5", "raggio = 0.5\nvita = 0")).unwrap_err().contains("vita"));
        let tracking = t.replace("punteggio = \"colpi\"", "punteggio = \"tracking\"");
        assert!(leggi(&tracking).unwrap_err().contains("vita"));
        assert_eq!(leggi(MIO).unwrap().regole.vita, 1, "di base un clic basta");
    }

    #[test]
    fn un_file_con_i_soli_campi_obbligatori_si_legge() {
        let s = leggi(MIO).unwrap();
        assert_eq!((s.id.as_str(), s.nome.as_str(), s.regole.sfere), ("mio", "Il mio", 2));
        assert_eq!(s.regole.durata_ms, 30_000.0, "30 secondi di standard");
        assert_eq!(s.regole.distanza, 12.0);
        assert_eq!(s.regole.movimento, TipoMovimento::Fermo);
    }

    #[test]
    fn senza_stanza_resta_quella_di_sempre_e_una_stanza_si_legge() {
        let s = leggi(MIO).unwrap();
        assert_eq!(s.regole.stanza, Stanza::STANDARD);
        assert!(!s.regole.sulla_parete);
        let stanza = "
[stanza]
larghezza = 12
altezza = 12
profondita = 14
occhio = 6
";
        let s = leggi(&format!("{MIO}{stanza}")).unwrap();
        assert_eq!(
            s.regole.stanza,
            Stanza { larghezza: 12.0, altezza: 12.0, profondita: 14.0, dietro: 1.0, occhio: 6.0, lato: 0.0 }
        );
        // L'occhio deve stare nella stanza.
        let fuori = stanza.replace("occhio = 6", "occhio = 12");
        assert!(leggi(&format!("{MIO}{fuori}")).unwrap_err().contains("stanza.occhio"));
        // Le sfere a 12 m (la distanza se manca) non stanno in una stanza profonda 11 m.
        let corta = format!("{MIO}{stanza}").replace("profondita = 14", "profondita = 11");
        assert!(leggi(&corta).unwrap_err().contains("oltre la parete"));
        // Un file di prima, senza stanza, con le sfere lontane e grandi: si legge come prima.
        let lontana = MIO.replace(
            "raggio = 0.5",
            "raggio = 1.5
distanza = 16",
        );
        assert!(leggi(&lontana).is_ok());
    }

    #[test]
    fn sulla_parete_la_zona_deve_stare_sulla_parete() {
        let stanza = "
[stanza]
larghezza = 12
altezza = 12
profondita = 11
occhio = 6
";
        let base = format!("{MIO}{stanza}").replace(
            "raggio = 0.5",
            "raggio = 0.3
sulla_parete = true",
        );
        assert!(leggi(&base).unwrap().regole.sulla_parete);
        // 40 gradi a destra e a sinistra, a 11 m, sono più di 9 m: fuori da una parete larga 12.
        let larga = base.replace("imbardata_gradi = 20", "imbardata_gradi = 40");
        assert!(leggi(&larga).unwrap_err().contains("esce dalla stanza"));
        // Tutti gli scenari "1wall" di aimpro stanno nella loro stanza (lo controlla già la lettura).
        let s = di_aimpro();
        let muri = s.iter().filter(|x| x.regole.sulla_parete).count();
        assert_eq!(muri, 4, "1wall6targets TE e small, Tile Frenzy, 1wall5targets_pasu");
    }

    #[test]
    fn un_file_messo_nella_cartella_compare_dopo_quelli_di_aimpro() {
        let d = cartella_di_prova("aggiunto");
        std::fs::write(d.join("mio.toml"), MIO).unwrap();
        std::fs::write(d.join("nota.txt"), "non è uno scenario").unwrap();
        let (s, avvisi) = carica(&d);
        assert!(avvisi.is_empty(), "{avvisi:?}");
        assert_eq!(s.len(), 26);
        assert_eq!(s[25].id, "mio");
        assert_eq!(s[25].file.as_deref(), Some(d.join("mio.toml").as_path()));
        assert_eq!(s[25].categoria, Categoria::StaticClicking, "senza categoria: dalle regole (sfere ferme)");
        assert_eq!(s[25].difficolta, Difficolta::Media);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn un_file_rovinato_da_un_avviso_e_gli_altri_restano() {
        let d = cartella_di_prova("rovinati");
        std::fs::write(d.join("a-rotto.toml"), "id = [non toml").unwrap();
        std::fs::write(d.join("b-fuori.toml"), MIO.replace("raggio = 0.5", "raggio = 50.0")).unwrap();
        std::fs::write(d.join("c-doppio.toml"), MIO.replace("\"mio\"", "\"tile-frenzy\"")).unwrap();
        std::fs::write(d.join("d-futuro.toml"), MIO.replace("formato = 1", "formato = 7")).unwrap();
        std::fs::write(d.join("e-sconosciuto.toml"), format!("colore = \"rosso\"\n{MIO}")).unwrap();
        std::fs::write(d.join("f-buono.toml"), MIO).unwrap();
        let (s, avvisi) = carica(&d);
        assert_eq!(s.len(), 26, "quelli di aimpro e quello buono");
        assert_eq!(s[25].id, "mio");
        assert_eq!(avvisi.len(), 5, "{avvisi:#?}");
        assert!(avvisi[0].starts_with("scenario a-rotto.toml saltato: riga 1"), "{}", avvisi[0]);
        assert!(avvisi[1].contains("bersagli.raggio = 50"), "{}", avvisi[1]);
        assert!(avvisi[2].contains("c'è già"), "{}", avvisi[2]);
        assert!(avvisi[3].contains("formato 7"), "{}", avvisi[3]);
        assert!(avvisi[4].contains("colore"), "{}", avvisi[4]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn senza_cartella_solo_quelli_di_aimpro() {
        let (s, avvisi) = carica(&std::env::temp_dir().join("aimpro-test-scenari-non-esiste"));
        assert_eq!((s.len(), avvisi.len()), (25, 0));
    }

    #[test]
    fn un_movimento_casuale_vuole_gli_intervalli() {
        let t = MIO.to_string() + "[movimento]\ntipo = \"casuale\"\nvelocita_gradi_s = 20\n";
        assert!(leggi(&t).unwrap_err().contains("cambio_min_ms"));
        let t = t + "cambio_min_ms = 300\ncambio_max_ms = 200\n";
        assert!(leggi(&t).unwrap_err().contains("cambio_max_ms"));
    }

    #[test]
    fn i_parametri_standard_e_i_limiti() {
        assert!(Parametri::STANDARD.standard());
        assert!(Parametri::default().standard());
        assert!(!Parametri { dimensione: 1.2, velocita: 1.0 }.standard());
        let p = Parametri { dimensione: 9.0, velocita: f64::NAN }.normalizzati();
        assert_eq!((p.dimensione, p.velocita), (2.0, 1.0));
        assert_eq!(Parametri { dimensione: 0.849_999, velocita: 0.1 }.normalizzati().dimensione, 0.85);
        let r = di_prova().into_iter().find(|s| s.id == "deriva").unwrap().regole;
        let c = r.con(Parametri { dimensione: 1.5, velocita: 2.0 });
        assert!((c.raggio - r.raggio * 1.5).abs() < 1e-12 && (c.velocita - r.velocita * 2.0).abs() < 1e-12);
        // Con le sfere ferme la velocità non conta: il giro resta standard.
        let veloce = Parametri { dimensione: 1.0, velocita: 1.5 };
        let scatto = di_prova().into_iter().find(|s| s.id == "scatto").unwrap().regole;
        assert!(scatto.parametri_che_valgono(veloce).standard());
        assert!(!r.parametri_che_valgono(veloce).standard());
    }

    #[test]
    fn l_avviso_dice_la_riga_giusta() {
        let t = MIO.replacen('\n', "\n\n\n\ncolore = \"rosso\"\n", 1);
        let riga = t.lines().position(|l| l.starts_with("colore")).unwrap() + 1;
        assert!(leggi(&t).unwrap_err().starts_with(&format!("riga {riga}:")), "{}", leggi(&t).unwrap_err());
    }

    #[test]
    fn una_sfera_troppo_grande_per_la_distanza_non_si_legge() {
        // Al 200% sarebbe una sfera di 4 m a 3 m dall'occhio.
        let t = MIO.replace("raggio = 0.5", "raggio = 2.0\ndistanza = 3.0");
        assert!(leggi(&t).unwrap_err().contains("troppo grande"), "{:?}", leggi(&t).err());
    }
}

#[cfg(test)]
mod prova_cartella {
    /// Solo a mano: `AIMPRO_CARTELLA_SCENARI=<cartella> cargo test --release carica_la_cartella -- --nocapture`.
    #[test]
    fn carica_la_cartella() {
        let Ok(c) = std::env::var("AIMPRO_CARTELLA_SCENARI") else { return };
        let t = std::time::Instant::now();
        let (s, avvisi) = super::carica(std::path::Path::new(&c));
        println!("{} scenari in {:?}, {} avvisi", s.len(), t.elapsed(), avvisi.len());
        for a in avvisi.iter().take(10) {
            println!("  {a}");
        }
    }
}
