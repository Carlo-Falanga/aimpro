//! La home, copiata da quella di KovaaK's (Carlo, 06/12/2026: "un 1 a 1", col blu al posto dell'arancione, le
//! scritte in inglese e adattata ad aimpro): la barra in alto (logo, gioco della sensibilità, STOP PLAYLIST, ultimo
//! scenario, PLAY, impostazioni, STATS, sensibilità, esci), lo Sandbox Browser a sinistra con scenari e playlist di
//! aimpro e proprie, a destra le Leaderboards (i propri giri migliori sullo scenario scelto: aimpro non ha
//! classifiche online) e la Playlist. Statistiche e Impostazioni sono pagine sotto la stessa barra.
//!
//! Tutto è disegnato a mano con egui, solo fuori dal giro, su una tela di 1920x1080 punti scalata sullo schermo
//! (`Tela`): le misure sono quelle dello screenshot di KovaaK's a 1920x1080.

use std::hash::Hash;

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Painter, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use crate::config::Config;
use crate::interfaccia::{self, ACCENTO, AVVISO, Azione, InfoMenu};
use crate::playlist::{self, InCorso, MAX_PLAYLIST, MAX_VOCI, Playlist, Scelta};
use crate::scenari::{LIMITI_PARAMETRO, Parametri, Scenario, TipoMovimento};
use crate::schermata_statistiche::{self, Vista};
use crate::sensibilita::Gioco;
use crate::statistiche::Statistiche;
use crate::storico::{GiroSalvato, Storico};

/// Le pagine: la home e, sotto la stessa barra, statistiche e impostazioni.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pagina {
    Home,
    Statistiche,
    Impostazioni,
}

/// Le schede dello Sandbox Browser, come le quattro di KovaaK's (online e locali diventano di aimpro e mie).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Scheda {
    #[default]
    ScenariAimpro,
    ScenariMiei,
    PlaylistAimpro,
    PlaylistMie,
}

impl Scheda {
    pub const TUTTE: [Scheda; 4] =
        [Scheda::ScenariAimpro, Scheda::ScenariMiei, Scheda::PlaylistAimpro, Scheda::PlaylistMie];

    pub fn nome(self) -> &'static str {
        match self {
            Scheda::ScenariAimpro => "AIMPRO SCENARIOS",
            Scheda::ScenariMiei => "MY SCENARIOS",
            Scheda::PlaylistAimpro => "AIMPRO PLAYLISTS",
            Scheda::PlaylistMie => "MY PLAYLISTS",
        }
    }

    pub fn scenari(self) -> bool {
        matches!(self, Scheda::ScenariAimpro | Scheda::ScenariMiei)
    }
}

/// L'ordine dell'elenco.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ordine {
    /// Come la libreria: per categoria.
    #[default]
    Categoria,
    TitoloAz,
    TitoloZa,
    /// Prima i preferiti, poi gli altri, ognuno nell'ordine della libreria.
    Preferiti,
}

impl Ordine {
    pub const TUTTI: [Ordine; 4] = [Ordine::Categoria, Ordine::TitoloAz, Ordine::TitoloZa, Ordine::Preferiti];

    pub fn nome(self) -> &'static str {
        match self {
            Ordine::Categoria => "CATEGORY",
            Ordine::TitoloAz => "TITLE (A-Z)",
            Ordine::TitoloZa => "TITLE (Z-A)",
            Ordine::Preferiti => "FAVORITES",
        }
    }
}

/// Gli scenari che passano la ricerca, nell'ordine scelto. La ricerca guarda nome, categoria e descrizione, senza
/// badare a maiuscole e accenti.
pub fn filtra<'a>(scenari: &'a [Scenario], ricerca: &str, ordine: Ordine, c: &Config) -> Vec<&'a Scenario> {
    let cerca = semplice(ricerca.trim());
    let mut v: Vec<&Scenario> = scenari
        .iter()
        .filter(|s| {
            cerca.is_empty()
                || semplice(&s.nome).contains(&cerca)
                || semplice(s.categoria.nome()).contains(&cerca)
                || semplice(&s.descrizione).contains(&cerca)
        })
        .collect();
    match ordine {
        Ordine::Categoria => {}
        Ordine::TitoloAz => v.sort_by_key(|s| s.nome.to_lowercase()),
        Ordine::TitoloZa => v.sort_by_key(|s| std::cmp::Reverse(s.nome.to_lowercase())),
        // Stabile: dentro i due gruppi resta l'ordine della libreria.
        Ordine::Preferiti => v.sort_by_key(|s| !c.preferito(&s.id)),
    }
    v
}

/// Minuscole e senza accenti, per la ricerca.
fn semplice(t: &str) -> String {
    t.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' => 'a',
            'è' | 'é' => 'e',
            'ì' | 'í' => 'i',
            'ò' | 'ó' => 'o',
            'ù' | 'ú' => 'u',
            c => c,
        })
        .collect()
}

/// Lo stato della home che resta fra un frame e l'altro (non si salva: le impostazioni stanno in `Config`).
#[derive(Clone, Debug)]
pub struct Home {
    pub pagina: Pagina,
    pub scheda: Scheda,
    pub ricerca: String,
    pub ordine: Ordine,
    /// La playlist mostrata a destra quando non se ne gioca una.
    pub scelta: Option<Scelta>,
    /// La playlist che si sta giocando.
    pub in_corso: Option<InCorso>,
    /// Il nome della playlist da creare.
    pub nome_nuova: String,
    /// La Leaderboard mostra solo i giri coi parametri standard (quelli che fanno record).
    pub solo_standard: bool,
    /// Le playlist partono in ordine casuale.
    pub casuale: bool,
    /// Le voci delle proprie playlist hanno la X per toglierle.
    pub modifica: bool,
    /// La propria playlist il cui cestino è armato: un secondo clic la cancella.
    pub da_togliere: Option<String>,
    /// L'avviso di un aggiornamento disponibile è stato chiuso (fino al prossimo avvio; download, errori ed esiti si
    /// vedono lo stesso).
    pub aggiornamento_chiuso: bool,
    /// Le playlist di aimpro, fatte una volta dalla libreria (con quanti scenari aveva).
    aimpro: (usize, Vec<Playlist>),
}

impl Default for Home {
    fn default() -> Self {
        Home {
            pagina: Pagina::Home,
            scheda: Scheda::ScenariAimpro,
            ricerca: String::new(),
            ordine: Ordine::Categoria,
            scelta: None,
            in_corso: None,
            nome_nuova: String::new(),
            solo_standard: true,
            casuale: false,
            modifica: false,
            da_togliere: None,
            aggiornamento_chiuso: false,
            aimpro: (0, Vec::new()),
        }
    }
}

impl Home {
    /// Un giro finito: se è quello di turno della playlist in corso, conta.
    pub fn giro_finito(&mut self, scenario: &str) {
        if let Some(p) = self.in_corso.as_mut() {
            p.giro_fatto(scenario);
        }
    }

    /// Lo scenario di turno nella playlist in corso, se ce n'è uno.
    pub fn prossimo(&self) -> Option<&str> {
        self.in_corso.as_ref().and_then(InCorso::attuale)
    }

    /// Fa partire `p` da capo: solo le voci il cui scenario c'è, in ordine casuale se scelto.
    fn parti(&mut self, p: &Playlist, mia: bool, scenari: &[Scenario], seme: u64) {
        let mut p = p.solo_esistenti(scenari);
        if self.casuale {
            p.mescola(seme);
        }
        self.in_corso = Some(InCorso::nuova(p, mia));
    }

    /// Le playlist di aimpro per questa libreria (rifatte solo se il numero di scenari cambia).
    fn aimpro(&mut self, scenari: &[Scenario]) -> Vec<Playlist> {
        if self.aimpro.0 != scenari.len() || self.aimpro.1.is_empty() {
            self.aimpro = (scenari.len(), playlist::di_aimpro(scenari));
        }
        std::mem::take(&mut self.aimpro.1)
    }
}

/// Quello che le pagine mostrano oltre alle impostazioni.
pub struct InfoHome<'a> {
    pub menu: InfoMenu<'a>,
    /// `None` finché il thread dello storico non ha finito.
    pub storico: Option<&'a Storico>,
    /// Le sintesi dei giri per la pagina Statistiche, e gli istanti per i periodi e la sessione.
    pub statistiche: &'a Statistiche,
    pub adesso_ms: i64,
    pub avvio_ms: i64,
}

// ---------------------------------------------------------------- tela, colori e pezzi

/// La tela di 1920x1080 punti, scalata e centrata sullo schermo: `p`, `r` e `f` prendono le misure dello
/// screenshot di KovaaK's e le portano sullo schermo vero.
#[derive(Clone, Copy)]
struct Tela {
    o: Pos2,
    k: f32,
}

impl Tela {
    fn di(schermo: Rect) -> Tela {
        let k = (schermo.width() / 1920.0).min(schermo.height() / 1080.0).max(0.1);
        // In orizzontale al centro; in verticale in alto, così su 16:10 la barra resta attaccata al bordo.
        Tela { o: pos2(schermo.center().x - 960.0 * k, schermo.top()), k }
    }

    fn p(self, x: f32, y: f32) -> Pos2 {
        self.o + vec2(x, y) * self.k
    }

    fn r(self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.p(x0, y0), self.p(x1, y1))
    }

    fn n(self, v: f32) -> f32 {
        v * self.k
    }

    fn f(self, dimensione: f32, peso: Peso) -> FontId {
        // Mai sotto i 10 pixel: sugli schermi piccoli le scritte minute restano leggibili.
        FontId::new((dimensione * self.k).max(10.0), peso.famiglia())
    }

    fn cr(self, raggio: f32) -> CornerRadius {
        CornerRadius::same((raggio * self.k).round().clamp(0.0, 255.0) as u8)
    }
}

/// I tre pesi di Roboto caricati da `interfaccia::stile`.
#[derive(Clone, Copy)]
enum Peso {
    Normale,
    Grassetto,
    Nero,
}

impl Peso {
    fn famiglia(self) -> FontFamily {
        match self {
            Peso::Normale => FontFamily::Proportional,
            Peso::Grassetto => FontFamily::Name(interfaccia::FONT_GRASSETTO.into()),
            Peso::Nero => FontFamily::Name(interfaccia::FONT_NERO.into()),
        }
    }
}

// Le misure sono quelle di KovaaK's, i colori in bianco e nero su una scala di grigi neutri più il lime (Carlo,
// 06/12/2026) solo per ciò che deve spiccare: PLAY, la scheda scelta, il proprio giro in classifica, lo scenario
// scelto, la voce di turno, i preferiti. I pulsanti normali sono grigio scuro con icone chiare, quelli spenti quasi
// del colore del fondo.
const PRIMARIO: Color32 = ACCENTO;
const BLU: Color32 = Color32::from_rgb(56, 56, 60);
const BLU_BORDO: Color32 = Color32::from_rgb(86, 86, 92);
const BLU_SPENTO: Color32 = Color32::from_rgb(36, 36, 39);
const BLU_SPENTO_BORDO: Color32 = Color32::from_rgb(60, 60, 65);
const BLU_SPENTO_TESTO: Color32 = Color32::from_rgb(132, 132, 138);
const VERDE: Color32 = PRIMARIO;
const VERDE_BORDO: Color32 = Color32::from_rgb(224, 255, 120);
const GIOCA_RIGA: Color32 = Color32::from_rgb(78, 78, 84);
const BIANCO: Color32 = Color32::from_rgb(238, 238, 240);
const NERO: Color32 = Color32::from_rgb(16, 16, 16);
const GRIGIO: Color32 = Color32::from_rgb(178, 178, 184);
const SPENTO: Color32 = Color32::from_rgb(118, 118, 124);
const LAVANDA: Color32 = Color32::from_rgb(150, 150, 156);
const ORO: Color32 = ACCENTO;
const STELLA: Color32 = Color32::from_rgb(64, 64, 69);
const LINEA: Color32 = Color32::from_rgb(76, 76, 82);
const FONDO_CAMPO: Color32 = Color32::from_rgb(18, 18, 20);
const FONDO_BARRA: Color32 = Color32::from_rgb(30, 30, 33);
const FONDO_TASTO_SCURO: Color32 = Color32::from_rgb(40, 40, 44);
const FONDO_PANNELLO: Color32 = Color32::from_rgba_premultiplied(30, 30, 33, 248);
const FONDO_TITOLO: Color32 = Color32::from_rgb(23, 23, 25);
const FONDO_DENTRO: Color32 = Color32::from_rgb(25, 25, 28);
const RIGA_SCURA: Color32 = Color32::from_rgb(33, 33, 36);
const RIGA_CHIARA: Color32 = Color32::from_rgb(40, 40, 44);
const VERDE_CODICE: Color32 = Color32::from_rgb(46, 46, 50);

/// Il colore di scritte e icone su un fondo: nero sui pulsanti chiari, bianco sugli altri.
fn sopra(fondo: Color32) -> Color32 {
    let l = 0.3 * fondo.r() as f32 + 0.59 * fondo.g() as f32 + 0.11 * fondo.b() as f32;
    if l > 150.0 { NERO } else { BIANCO }
}

fn testo(p: &Painter, pos: Pos2, align: Align2, t: impl ToString, font: FontId, colore: Color32) -> Rect {
    p.text(pos, align, t.to_string(), font, colore)
}

/// Una scritta allineata a sinistra e centrata in verticale su `pos`, tagliata con "…" oltre `larghezza`.
fn testo_corto(p: &Painter, pos: Pos2, t: &str, font: FontId, colore: Color32, larghezza: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(t.to_string(), font, colore);
    job.wrap = egui::text::TextWrapping::truncate_at_width(larghezza);
    let g = p.layout_job(job);
    p.galley(pos - vec2(0.0, g.size().y / 2.0), g, colore);
}

/// Un pulsante disegnato a mano: fondo, bordo sottile, un po' più chiaro sotto il mouse.
fn tasto(
    ui: &Ui,
    tl: Tela,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    fondo: Color32,
    bordo: Option<Color32>,
) -> Response {
    let risposta = ui.interact(r, ui.scope_id().with(id), Sense::click());
    // Un pulsante spento (fondo BLU_SPENTO) non si schiarisce sotto il mouse.
    let fondo = if risposta.hovered() && fondo != BLU_SPENTO { piu_chiaro(fondo) } else { fondo };
    let p = ui.painter();
    p.rect_filled(r, tl.cr(3.0), fondo);
    if let Some(b) = bordo {
        p.rect_stroke(r, tl.cr(3.0), Stroke::new(1.0, b), StrokeKind::Inside);
    }
    risposta
}

/// Un pulsante con un'icona al centro: bianca o nera secondo il fondo, grigia se il pulsante è spento.
fn tasto_icona(
    ui: &Ui,
    tl: Tela,
    r: Rect,
    id: impl Hash + std::fmt::Debug,
    fondo: Color32,
    icona: Icona,
) -> Response {
    let risposta = tasto(ui, tl, r, id, fondo, None);
    let colore = if fondo == BLU_SPENTO { BLU_SPENTO_TESTO } else { sopra(fondo) };
    icona.disegna(ui.painter(), r, colore);
    risposta
}

fn piu_chiaro(c: Color32) -> Color32 {
    let su = |v: u8| v.saturating_add(((255 - v) as f32 * 0.14) as u8);
    Color32::from_rgba_premultiplied(su(c.r()), su(c.g()), su(c.b()), c.a())
}

/// Le icone, disegnate a mano: il font non ha questi simboli.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Icona {
    Gioca,
    Ferma,
    Avanti,
    Indietro,
    Ingranaggio,
    Spegni,
    Stella,
    Croce,
    Cestino,
    Lente,
    Piu,
    Carica,
    Copia,
    Orologio,
    Andamento,
    Grafico,
    Mescola,
    Ricomincia,
    Matita,
    Giu,
    Spunta,
}

impl Icona {
    /// Disegna l'icona nel quadrato centrato in `r`.
    fn disegna(self, p: &Painter, r: Rect, c: Color32) {
        use std::f32::consts::{FRAC_PI_2, PI, TAU};
        let o = r.center();
        let s = r.width().min(r.height()) * 0.3;
        let linea = Stroke::new((s * 0.24).max(1.4), c);
        let poligono = |punti: Vec<Pos2>| Shape::convex_polygon(punti, c, Stroke::NONE);
        let arco = |da: f32, a: f32, raggio: f32| {
            Shape::line(
                (0..=20)
                    .map(|i| {
                        o + vec2(
                            (da + (a - da) * i as f32 / 20.0).cos(),
                            (da + (a - da) * i as f32 / 20.0).sin(),
                        ) * raggio
                    })
                    .collect(),
                linea,
            )
        };
        match self {
            Icona::Gioca => {
                p.add(poligono(vec![o + vec2(-s * 0.75, -s), o + vec2(s, 0.0), o + vec2(-s * 0.75, s)]));
            }
            Icona::Ferma => {
                p.rect_filled(Rect::from_center_size(o, vec2(s * 1.7, s * 1.7)), CornerRadius::same(1), c);
            }
            Icona::Avanti | Icona::Indietro => {
                let v = if self == Icona::Avanti { 1.0 } else { -1.0 };
                p.add(poligono(
                    [(-0.9, -1.0), (0.5, 0.0), (-0.9, 1.0)]
                        .iter()
                        .map(|(x, y)| o + vec2(x * s * v, y * s))
                        .collect(),
                ));
                let x = o.x + 0.75 * s * v;
                p.rect_filled(
                    Rect::from_min_max(
                        pos2(x.min(x + 0.3 * s * v), o.y - s),
                        pos2(x.max(x + 0.3 * s * v), o.y + s),
                    ),
                    CornerRadius::ZERO,
                    c,
                );
            }
            Icona::Ingranaggio => {
                for i in 0..8 {
                    let a = i as f32 * TAU / 8.0;
                    let d = vec2(a.cos(), a.sin());
                    p.line_segment([o + d * s * 0.8, o + d * s * 1.3], Stroke::new(s * 0.5, c));
                }
                p.circle_stroke(o, s * 0.8, Stroke::new(s * 0.36, c));
            }
            Icona::Spegni => {
                p.add(arco(-FRAC_PI_2 + 0.8, -FRAC_PI_2 + TAU - 0.8, s * 1.05));
                p.line_segment([o - vec2(0.0, s * 1.3), o - vec2(0.0, s * 0.25)], linea);
            }
            Icona::Stella => {
                let punti: Vec<Pos2> = (0..10)
                    .map(|i| {
                        let a = -FRAC_PI_2 + i as f32 * PI / 5.0;
                        o + vec2(a.cos(), a.sin()) * if i % 2 == 0 { s * 1.35 } else { s * 0.6 }
                    })
                    .collect();
                for i in 0..10 {
                    p.add(Shape::convex_polygon(
                        vec![o, punti[i], punti[(i + 1) % 10]],
                        c,
                        Stroke::new(0.6, c),
                    ));
                }
            }
            Icona::Croce => {
                let l = Stroke::new(s * 0.42, c);
                p.line_segment([o + vec2(-s, -s) * 0.75, o + vec2(s, s) * 0.75], l);
                p.line_segment([o + vec2(-s, s) * 0.75, o + vec2(s, -s) * 0.75], l);
            }
            Icona::Cestino => {
                p.rect_filled(
                    Rect::from_min_max(o + vec2(-s * 0.65, -s * 0.5), o + vec2(s * 0.65, s * 1.1)),
                    CornerRadius::same(1),
                    c,
                );
                p.rect_filled(
                    Rect::from_min_max(o + vec2(-s * 0.9, -s * 0.9), o + vec2(s * 0.9, -s * 0.65)),
                    CornerRadius::ZERO,
                    c,
                );
                p.rect_filled(
                    Rect::from_min_max(o + vec2(-s * 0.3, -s * 1.15), o + vec2(s * 0.3, -s * 0.9)),
                    CornerRadius::ZERO,
                    c,
                );
            }
            Icona::Lente => {
                p.circle_stroke(o - vec2(s * 0.25, s * 0.25), s * 0.7, linea);
                p.line_segment(
                    [o + vec2(s * 0.25, s * 0.25), o + vec2(s * 1.0, s * 1.0)],
                    Stroke::new(s * 0.34, c),
                );
            }
            Icona::Piu => {
                let l = Stroke::new(s * 0.34, c);
                p.line_segment([o - vec2(s, 0.0), o + vec2(s, 0.0)], l);
                p.line_segment([o - vec2(0.0, s), o + vec2(0.0, s)], l);
            }
            Icona::Carica => {
                p.rect_filled(
                    Rect::from_min_max(o + vec2(-s * 0.28, -s * 1.05), o + vec2(s * 0.28, s * 0.1)),
                    CornerRadius::ZERO,
                    c,
                );
                p.add(poligono(vec![
                    o + vec2(-s * 0.8, 0.0),
                    o + vec2(s * 0.8, 0.0),
                    o + vec2(0.0, s * 0.85),
                ]));
                p.rect_filled(
                    Rect::from_min_max(o + vec2(-s * 0.8, s * 0.95), o + vec2(s * 0.8, s * 1.15)),
                    CornerRadius::ZERO,
                    c,
                );
            }
            Icona::Copia => {
                let dietro = Rect::from_min_max(o + vec2(-s * 0.95, -s * 1.05), o + vec2(s * 0.45, s * 0.55));
                let davanti = dietro.translate(vec2(s * 0.5, s * 0.5));
                p.rect_stroke(dietro, CornerRadius::same(2), linea, StrokeKind::Middle);
                p.rect_stroke(davanti, CornerRadius::same(2), linea, StrokeKind::Middle);
            }
            Icona::Orologio => {
                p.add(arco(-PI * 0.75, PI * 1.1, s * 1.05));
                p.add(poligono(vec![
                    o + vec2(-s * 1.35, -s * 0.95),
                    o + vec2(-s * 0.45, -s * 0.95),
                    o + vec2(-s * 0.9, -s * 0.25),
                ]));
                p.line_segment([o, o - vec2(0.0, s * 0.65)], linea);
                p.line_segment([o, o + vec2(s * 0.5, s * 0.3)], linea);
            }
            Icona::Andamento => {
                let punti =
                    [(-1.3, 0.3), (-0.75, -0.4), (-0.2, 0.35), (0.35, -0.25), (0.75, 0.25), (1.3, -0.55)];
                p.add(Shape::line(
                    punti.iter().map(|(x, y)| o + vec2(*x, *y) * s).collect(),
                    Stroke::new(s * 0.32, c),
                ));
            }
            Icona::Grafico => {
                for (x, alto) in [(-0.9, 0.55), (-0.15, 1.1), (0.6, 0.2)] {
                    p.rect_filled(
                        Rect::from_min_max(o + vec2(x * s, -alto * s), o + vec2((x + 0.6) * s, s)),
                        CornerRadius::ZERO,
                        c,
                    );
                }
            }
            Icona::Mescola => {
                let l = Stroke::new(s * 0.26, c);
                p.line_segment([o + vec2(-s, -s * 0.6), o + vec2(s * 0.5, s * 0.6)], l);
                p.line_segment([o + vec2(-s, s * 0.6), o + vec2(s * 0.5, -s * 0.6)], l);
                for y in [-0.6, 0.6] {
                    p.add(poligono(vec![
                        o + vec2(s * 0.4, (y - 0.4) * s),
                        o + vec2(s * 1.15, y * s),
                        o + vec2(s * 0.4, (y + 0.4) * s),
                    ]));
                }
            }
            Icona::Ricomincia => {
                p.add(arco(-PI * 0.35, PI * 1.45, s * 0.95));
                let a = -PI * 0.35;
                let fine = o + vec2(a.cos(), a.sin()) * s * 0.95;
                p.add(poligono(vec![
                    fine + vec2(-s * 0.15, -s * 0.6),
                    fine + vec2(s * 0.55, s * 0.05),
                    fine + vec2(-s * 0.35, s * 0.3),
                ]));
            }
            Icona::Matita => {
                let d = vec2(1.0, -1.0).normalized();
                let n = vec2(d.y, -d.x) * s * 0.32;
                let a = o - d * s * 0.7;
                let b = o + d * s * 1.15;
                p.add(poligono(vec![a + n, b + n, b - n, a - n]));
                p.add(poligono(vec![a + n, a - n, o - d * s * 1.25]));
            }
            Icona::Giu => {
                p.add(poligono(vec![
                    o + vec2(-s * 0.85, -s * 0.45),
                    o + vec2(s * 0.85, -s * 0.45),
                    o + vec2(0.0, s * 0.55),
                ]));
            }
            Icona::Spunta => {
                p.add(Shape::line(
                    vec![o + vec2(-s, 0.0), o + vec2(-s * 0.3, s * 0.75), o + vec2(s, -s * 0.8)],
                    Stroke::new(s * 0.35, c),
                ));
            }
        }
    }
}

/// Un pannello di KovaaK's: angoli tondi, bordo chiaro sottile, la fascia scura del titolo.
fn pannello(p: &Painter, tl: Tela, r: Rect, fascia: f32, titolo: &str, icona: Option<Icona>) {
    p.rect(
        r,
        tl.cr(12.0),
        FONDO_PANNELLO,
        Stroke::new(1.0, Color32::from_white_alpha(46)),
        StrokeKind::Inside,
    );
    let f = Rect::from_min_size(r.min, vec2(r.width(), tl.n(fascia)));
    let raggio = (12.0 * tl.k).round() as u8;
    p.rect_filled(f.shrink(1.0), CornerRadius { nw: raggio, ne: raggio, sw: 0, se: 0 }, FONDO_TITOLO);
    let mut x = r.left() + tl.n(22.0);
    if let Some(i) = icona {
        i.disegna(
            p,
            Rect::from_center_size(pos2(x + tl.n(11.0), f.center().y), vec2(tl.n(30.0), tl.n(30.0))),
            LAVANDA,
        );
        x += tl.n(29.0);
    }
    testo(p, pos2(x, f.center().y), Align2::LEFT_CENTER, titolo, tl.f(28.0, Peso::Grassetto), LAVANDA);
}

/// Una barra di scorrimento come quella di KovaaK's: maniglia bianca su binario grigio, senza spazi fra le righe.
fn stile_elenco(ui: &mut Ui, tl: Tela) {
    let s = ui.spacing_mut();
    s.scroll = egui::style::ScrollStyle::solid();
    s.scroll.bar_width = tl.n(9.0);
    s.scroll.bar_inner_margin = tl.n(3.0);
    s.scroll.bar_outer_margin = 0.0;
    s.item_spacing = vec2(0.0, 0.0);
    let v = ui.visuals_mut();
    v.extreme_bg_color = Color32::from_rgb(71, 69, 74);
    v.widgets.inactive.bg_fill = BIANCO;
    v.widgets.hovered.bg_fill = BIANCO;
    v.widgets.active.bg_fill = Color32::from_gray(215);
}

/// Un campo di testo bianco con la scritta scura, come la ricerca di KovaaK's.
fn campo(
    ui: &mut Ui,
    tl: Tela,
    r: Rect,
    valore: &mut String,
    suggerimento: &str,
    dimensione: f32,
    bordo: bool,
) -> Response {
    if bordo {
        ui.painter().rect(r, tl.cr(4.0), FONDO_CAMPO, Stroke::new(1.0, LINEA), StrokeKind::Inside);
    }
    let alto = tl.n(dimensione * 1.25);
    let dentro = Rect::from_center_size(r.center(), vec2(r.width() - tl.n(16.0), alto));
    ui.scope_builder(UiBuilder::new().max_rect(dentro), |ui| {
        let v = ui.visuals_mut();
        v.text_cursor.stroke.color = BIANCO;
        v.selection.bg_fill = Color32::from_gray(90);
        v.selection.stroke.color = BIANCO;
        ui.put(
            dentro,
            egui::TextEdit::singleline(valore)
                .char_limit(40)
                .frame(Frame::new())
                .font(tl.f(dimensione, Peso::Normale))
                .text_color(BIANCO)
                .hint_text(RichText::new(suggerimento).font(tl.f(dimensione, Peso::Normale)).color(SPENTO)),
        )
    })
    .inner
}

/// Il punteggio come lo mostra la home: i colpi interi, il tracking al centesimo in percento, i punti di KovaaK's
/// al decimo.
fn punteggio(v: f64, formato: interfaccia::Formato) -> String {
    match formato {
        interfaccia::Formato::Percento => format!("{v:.2}%"),
        interfaccia::Formato::Colpi => format!("{v:.0}"),
        interfaccia::Formato::Punti => format!("{v:.1}"),
    }
}

fn trova<'a>(scenari: &'a [Scenario], id: &str) -> Option<&'a Scenario> {
    scenari.iter().find(|s| s.id == id)
}

/// Un seme che cambia a ogni partenza, per l'ordine casuale delle playlist.
fn seme(info: &InfoHome) -> u64 {
    info.adesso_ms as u64 ^ 0x9E37_79B9_7F4A_7C15
}

// ---------------------------------------------------------------- la pagina

/// La home intera: la barra in alto e la pagina sotto.
pub fn home(ui: &mut Ui, h: &mut Home, c: &mut Config, vista: &mut Vista, info: &InfoHome) -> Azione {
    let mut azione = Azione::Nessuna;
    egui::CentralPanel::no_frame().show(ui, |ui| {
        let tl = Tela::di(ui.max_rect());
        let aimpro = h.aimpro(info.menu.scenari);
        let mut a = barra(ui, tl, h, c, vista, info);
        // Un cestino armato vale solo finché si vedono le proprie playlist.
        if h.pagina != Pagina::Home || h.scheda != Scheda::PlaylistMie {
            h.da_togliere = None;
        }
        let pagina = match h.pagina {
            Pagina::Home => principale(ui, tl, h, c, info, &aimpro),
            Pagina::Statistiche => pagina_piena(ui, tl, "STATS", Icona::Andamento, |ui| match info.storico {
                Some(s) => schermata_statistiche::mostra(
                    ui,
                    vista,
                    info.statistiche,
                    info.menu.scenari,
                    s.saltati,
                    info.adesso_ms,
                    info.avvio_ms,
                ),
                None => attesa_storico(ui),
            }),
            // Le impostazioni in una finestra sopra la home (Carlo, 06/12/2026: "una modale", con la X): si chiude
            // con la X, con Esc o cliccando fuori.
            Pagina::Impostazioni => {
                let sotto = principale(ui, tl, h, c, info, &aimpro);
                let a = impostazioni_modale(ui, tl, h, c, info);
                if a != Azione::Nessuna { a } else { sotto }
            }
        };
        h.aimpro.1 = aimpro;
        if pagina != Azione::Nessuna {
            a = pagina;
        }
        // La versione in basso a sinistra, come quella di KovaaK's.
        let versione = info.menu.build.map_or("local build".to_string(), |b| format!("build {b}"));
        testo(
            ui.painter(),
            tl.p(3.0, 1068.0),
            Align2::LEFT_CENTER,
            versione,
            tl.f(13.0, Peso::Normale),
            GRIGIO,
        );
        azione = a;
    });
    // L'aggiornamento nel riquadro in basso a sinistra, dove KovaaK's mostra i suoi avvisi.
    let stato = info.menu.aggiornamento;
    let nascosto = h.aggiornamento_chiuso && matches!(stato, crate::aggiornamento::Stato::Disponibile(_));
    if !matches!(stato, crate::aggiornamento::Stato::Nessuno) && !nascosto {
        let tl = Tela::di(ui.ctx().content_rect());
        egui::Area::new(egui::Id::unique("aggiornamento"))
            .anchor(Align2::LEFT_BOTTOM, [tl.n(15.0), -tl.n(26.0)])
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(FONDO_BARRA)
                    .stroke(Stroke::new(1.0, Color32::from_white_alpha(200)))
                    .corner_radius(tl.cr(6.0))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_max_width(tl.n(420.0));
                        // Sta sopra i cursori dei bersagli: si chiude con Hide.
                        if ui.small_button("Hide").clicked() {
                            h.aggiornamento_chiuso = true;
                        }
                        let a = interfaccia::aggiornamento(ui, info.menu.build, info.menu.aggiornamento);
                        if a != Azione::Nessuna {
                            azione = a;
                        }
                    });
            });
    }
    azione
}

/// Statistiche e impostazioni: un pannello unico sotto la barra, con la sua fascia del titolo.
fn pagina_piena(
    ui: &mut Ui,
    tl: Tela,
    titolo: &str,
    icona: Icona,
    contenuto: impl FnOnce(&mut Ui) -> Azione,
) -> Azione {
    let r = tl.r(28.0, 80.0, 1876.0, 1044.0);
    pannello(ui.painter(), tl, r, 62.0, titolo, Some(icona));
    let dentro = tl.r(50.0, 158.0, 1854.0, 1030.0);
    ui.scope_builder(UiBuilder::new().max_rect(dentro).id_salt(titolo), |ui| {
        ui.set_clip_rect(dentro);
        contenuto(ui)
    })
    .inner
}

/// La finestra delle impostazioni, al centro sopra la home scurita.
fn impostazioni_modale(ui: &mut Ui, tl: Tela, h: &mut Home, c: &mut Config, info: &InfoHome) -> Azione {
    let cornice = Frame::new()
        .fill(FONDO_BARRA)
        .stroke(Stroke::new(1.0, LINEA))
        .corner_radius(tl.cr(10.0))
        .inner_margin(egui::Margin::same(tl.n(22.0) as i8));
    let mut chiudi = false;
    let risposta = egui::Modal::new(egui::Id::unique("impostazioni"))
        .frame(cornice)
        .backdrop_color(Color32::from_black_alpha(160))
        .show(ui.ctx(), |ui| {
            let larga = tl.n(760.0).min(ui.ctx().content_rect().width() - 40.0);
            ui.set_width(larga);
            // Il titolo e la X.
            let (fascia, _) = ui.allocate_exact_size(vec2(larga, tl.n(44.0)), Sense::hover());
            let p = ui.painter().clone();
            let icona = Rect::from_min_size(fascia.left_top(), vec2(tl.n(36.0), fascia.height()));
            Icona::Ingranaggio.disegna(&p, icona, BIANCO);
            testo(
                &p,
                fascia.left_center() + vec2(tl.n(46.0), 0.0),
                Align2::LEFT_CENTER,
                "SETTINGS",
                tl.f(30.0, Peso::Grassetto),
                BIANCO,
            );
            let x =
                Rect::from_min_size(fascia.right_top() - vec2(tl.n(40.0), 0.0), vec2(tl.n(40.0), tl.n(40.0)));
            if tasto_icona(ui, tl, x, "chiudi-impostazioni", BLU, Icona::Croce)
                .on_hover_text("Close (Esc)")
                .clicked()
            {
                chiudi = true;
            }
            ui.add_space(tl.n(10.0));
            // Alta quanto il contenuto, fino a 820 punti: lo spazio sotto la finestra non conta (egui la mette al
            // centro solo dal frame dopo, quindi `available_height` del primo frame la taglierebbe a metà).
            let alta = tl.n(820.0).min(ui.ctx().content_rect().height() - 160.0);
            egui::ScrollArea::vertical()
                .id_salt("impostazioni")
                .max_height(alta)
                .min_scrolled_height(alta)
                .auto_shrink([false, true])
                .show(ui, |ui| interfaccia::impostazioni(ui, c, &info.menu))
                .inner
        });
    if chiudi || risposta.should_close() {
        h.pagina = Pagina::Home;
    }
    risposta.inner
}

fn attesa_storico(ui: &mut Ui) -> Azione {
    ui.label(RichText::new("Loading your runs…").color(SPENTO));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    Azione::Nessuna
}

/// La barra in alto, alle misure di KovaaK's.
fn barra(ui: &mut Ui, tl: Tela, h: &mut Home, c: &mut Config, vista: &mut Vista, info: &InfoHome) -> Azione {
    let mut azione = Azione::Nessuna;
    let p = ui.painter().clone();
    p.rect(
        tl.r(28.0, -14.0, 1876.0, 56.0),
        tl.cr(12.0),
        FONDO_BARRA,
        Stroke::new(1.0, LINEA),
        StrokeKind::Inside,
    );
    let separatore = |x: f32| {
        p.line_segment([tl.p(x, 10.0), tl.p(x, 46.0)], Stroke::new(1.0, Color32::from_white_alpha(55)));
    };

    // Il logo: il mirino in lime (lo stesso dell'icona, `icona/aimpro.ico`) e il nome. Riporta alla home.
    let logo = ui.interact(tl.r(36.0, 4.0, 270.0, 52.0), ui.scope_id().with("logo"), Sense::click());
    let centro = tl.p(62.0, 28.0);
    p.circle_stroke(centro, tl.n(15.0), Stroke::new(tl.n(4.5), PRIMARIO));
    p.circle_filled(centro, tl.n(5.0), PRIMARIO);
    p.line_segment(
        [centro + vec2(tl.n(15.0), 0.0), centro + vec2(tl.n(25.0), 0.0)],
        Stroke::new(tl.n(4.5), PRIMARIO),
    );
    testo(&p, tl.p(92.0, 29.0), Align2::LEFT_CENTER, "AIMPRO", tl.f(40.0, Peso::Nero), BIANCO);
    if logo.on_hover_text("Home").clicked() {
        h.pagina = Pagina::Home;
    }

    // Il gioco della sensibilità, dove KovaaK's ha la modalità ("Sandbox").
    let scelta_gioco = tl.r(300.0, 12.0, 470.0, 44.0);
    let r_gioco = tasto(ui, tl, scelta_gioco, "gioco", FONDO_CAMPO, Some(LINEA));
    testo(&p, tl.p(313.0, 28.0), Align2::LEFT_CENTER, c.gioco.nome(), tl.f(19.0, Peso::Normale), BIANCO);
    let freccia = tl.r(438.0, 12.0, 470.0, 44.0);
    p.rect_filled(freccia.shrink(1.0), tl.cr(3.0), BLU);
    Icona::Giu.disegna(&p, freccia, BIANCO);
    egui::Popup::menu(&r_gioco.on_hover_text("The game your sensitivity comes from")).show(|ui| {
        ui.set_min_width(tl.n(170.0));
        for g in Gioco::TUTTI {
            if ui.selectable_label(c.gioco == g, g.nome()).clicked() && c.gioco != g {
                interfaccia::cambia_gioco(c, g);
                azione = Azione::Impostazioni;
            }
        }
    });
    separatore(490.0);

    // STOP PLAYLIST: acceso solo con una playlist in corso.
    let stop = tl.r(510.0, 12.0, 676.0, 44.0);
    let in_corso = h.in_corso.is_some();
    let (fondo, bordo, scritta) =
        if in_corso { (BLU, BLU_BORDO, BIANCO) } else { (BLU_SPENTO, BLU_SPENTO_BORDO, BLU_SPENTO_TESTO) };
    let r_stop = tasto(ui, tl, stop, "stop", fondo, Some(bordo));
    testo(&p, stop.center(), Align2::CENTER_CENTER, "STOP PLAYLIST", tl.f(21.0, Peso::Grassetto), scritta);
    if r_stop.clicked() && in_corso {
        h.scelta = h.in_corso.take().map(|g| g.scelta());
    }
    separatore(700.0);

    // L'ultimo scenario giocato, dove KovaaK's ha la cronologia.
    let ultimo = info
        .storico
        .and_then(Storico::ultimo)
        .map(|g| g.scenario.clone())
        .filter(|id| trova(info.menu.scenari, id).is_some());
    let storia = tl.r(829.0, 12.0, 875.0, 44.0);
    let (fondo, bordo) = if ultimo.is_some() { (BLU, BLU_BORDO) } else { (BLU_SPENTO, BLU_SPENTO_BORDO) };
    let r_storia = tasto(ui, tl, storia, "ultimo", fondo, Some(bordo));
    Icona::Orologio.disegna(&p, storia, if ultimo.is_some() { BIANCO } else { BLU_SPENTO_TESTO });
    if r_storia.on_hover_text("Pick the last scenario you played").clicked()
        && let Some(id) = ultimo
    {
        c.scenario = id;
        h.pagina = Pagina::Home;
    }

    // PLAY: lo scenario scelto, o quello di turno della playlist in corso.
    let play = tl.r(892.0, 5.0, 1060.0, 51.0);
    let si = interfaccia::si_gioca(&info.menu);
    let (fondo, bordo, scritta) =
        if si { (VERDE, VERDE_BORDO, NERO) } else { (BLU_SPENTO, BLU_SPENTO_BORDO, BLU_SPENTO_TESTO) };
    let r_play = tasto(ui, tl, play, "play", fondo, Some(bordo));
    Icona::Gioca.disegna(&p, tl.r(918.0, 10.0, 954.0, 46.0), scritta);
    testo(&p, tl.p(960.0, 29.0), Align2::LEFT_CENTER, "PLAY", tl.f(33.0, Peso::Grassetto), scritta);
    if r_play.on_hover_text(cosa_gioca(h, c, info)).clicked() && interfaccia::si_gioca(&info.menu) {
        if let Some(id) = h.prossimo() {
            c.scenario = id.to_string();
        }
        azione = Azione::Inizia;
    }
    let ingranaggio = tl.r(1076.0, 12.0, 1124.0, 44.0);
    if tasto(ui, tl, ingranaggio, "impostazioni", BLU, Some(BLU_BORDO)).on_hover_text("Settings").clicked() {
        h.pagina = Pagina::Impostazioni;
    }
    Icona::Ingranaggio.disegna(&p, ingranaggio, BIANCO);
    separatore(1260.0);

    let stats = tl.r(1284.0, 12.0, 1397.0, 44.0);
    if tasto(ui, tl, stats, "stats", BLU, Some(BLU_BORDO)).clicked() {
        vista.scenario = c.scenario.clone();
        vista.dettaglio = None;
        h.pagina = Pagina::Statistiche;
    }
    Icona::Andamento.disegna(&p, tl.r(1292.0, 16.0, 1322.0, 40.0), BIANCO);
    testo(&p, tl.p(1327.0, 28.5), Align2::LEFT_CENTER, "STATS", tl.f(22.0, Peso::Grassetto), BIANCO);

    // Dove KovaaK's ha il profilo: la sensibilità in uso. Porta alle impostazioni.
    let profilo = tl.r(1500.0, 5.0, 1705.0, 51.0);
    let r_profilo = tasto(ui, tl, profilo, "profilo", FONDO_TASTO_SCURO, None);
    let avatar = tl.p(1526.0, 28.0);
    p.circle_filled(avatar, tl.n(18.0), BLU_SPENTO);
    p.circle_stroke(avatar, tl.n(9.0), Stroke::new(tl.n(2.5), BIANCO));
    p.circle_filled(avatar, tl.n(2.5), BIANCO);
    let sens = format!("{} · {:.0} DPI", sensibilita_breve(c.sensibilita), c.dpi);
    testo(&p, tl.p(1553.0, 28.0), Align2::LEFT_CENTER, sens, tl.f(21.0, Peso::Normale), BIANCO);
    if r_profilo.on_hover_text(c.gioco.nome_sensibilita()).clicked() {
        h.pagina = Pagina::Impostazioni;
    }

    let spegni = tl.r(1804.0, 12.0, 1850.0, 44.0);
    if tasto(ui, tl, spegni, "esci", FONDO_TASTO_SCURO, Some(LINEA)).on_hover_text("Quit aimpro").clicked() {
        azione = Azione::Chiudi;
    }
    Icona::Spegni.disegna(&p, spegni, BIANCO);
    azione
}

/// La sensibilità senza zeri in fondo: 1.2, 0.85, 2.
fn sensibilita_breve(v: f64) -> String {
    let t = format!("{v:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Cosa fa partire PLAY, per il suggerimento sul pulsante.
fn cosa_gioca(h: &Home, c: &Config, info: &InfoHome) -> String {
    let id = h.prossimo().unwrap_or(&c.scenario);
    let nome = trova(info.menu.scenari, id).or(info.menu.scenari.first()).map_or(id, |s| s.nome.as_str());
    if !interfaccia::si_gioca(&info.menu) {
        return "Wait for the update to finish".into();
    }
    format!("Play {nome}")
}

/// La home vera: il browser a sinistra, Leaderboards e Playlist a destra.
fn principale(
    ui: &mut Ui,
    tl: Tela,
    h: &mut Home,
    c: &mut Config,
    info: &InfoHome,
    aimpro: &[Playlist],
) -> Azione {
    let a = browser(ui, tl, h, c, info, aimpro);
    leaderboard(ui, tl, h, c, info);
    let b = pannello_playlist(ui, tl, h, c, info, aimpro);
    if a != Azione::Nessuna { a } else { b }
}

// ---------------------------------------------------------------- il browser

fn browser(
    ui: &mut Ui,
    tl: Tela,
    h: &mut Home,
    c: &mut Config,
    info: &InfoHome,
    aimpro: &[Playlist],
) -> Azione {
    let mut azione = Azione::Nessuna;
    let p = ui.painter().clone();
    pannello(&p, tl, tl.r(28.0, 80.0, 1004.0, 1044.0), 62.0, "SANDBOX BROWSER", None);

    // Le quattro schede.
    let mut x = 52.0;
    for s in Scheda::TUTTE {
        let font = tl.f(20.0, Peso::Grassetto);
        let largo = p.layout_no_wrap(s.nome().to_string(), font.clone(), BIANCO).size().x / tl.k + 14.0;
        let r = tl.r(x, 151.0, x + largo, 181.0);
        let scelta = h.scheda == s;
        let (fondo, bordo, scritta) = if scelta {
            (PRIMARIO, VERDE_BORDO, NERO)
        } else {
            (BLU_SPENTO, BLU_SPENTO_BORDO, BLU_SPENTO_TESTO)
        };
        if tasto(ui, tl, r, ("scheda", s.nome()), fondo, Some(bordo)).clicked() && !scelta {
            h.scheda = s;
            h.ricerca.clear();
        }
        testo(&p, r.center(), Align2::CENTER_CENTER, s.nome(), font, scritta);
        x += largo + 17.0;
    }
    p.rect_filled(tl.r(50.0, 188.0, 983.0, 1030.0), tl.cr(8.0), FONDO_DENTRO);

    // Conteggio, ricerca con la X e ordine.
    let scenari: Vec<&Scenario> = match h.scheda {
        Scheda::ScenariAimpro => filtra(info.menu.scenari, &h.ricerca, h.ordine, c)
            .into_iter()
            .filter(|s| s.file.is_none())
            .collect(),
        Scheda::ScenariMiei => filtra(info.menu.scenari, &h.ricerca, h.ordine, c)
            .into_iter()
            .filter(|s| s.file.is_some())
            .collect(),
        _ => Vec::new(),
    };
    let cerca = semplice(h.ricerca.trim());
    let mut playlist: Vec<(bool, Playlist)> = match h.scheda {
        Scheda::PlaylistAimpro => aimpro.iter().map(|p| (false, p.clone())).collect(),
        Scheda::PlaylistMie => c.playlist.iter().map(|p| (true, p.clone())).collect(),
        _ => Vec::new(),
    };
    playlist.retain(|(_, p)| cerca.is_empty() || semplice(&p.nome).contains(&cerca));
    match h.ordine {
        Ordine::TitoloAz => playlist.sort_by_key(|(_, p)| p.nome.to_lowercase()),
        Ordine::TitoloZa => playlist.sort_by_key(|(_, p)| std::cmp::Reverse(p.nome.to_lowercase())),
        _ => {}
    }
    let conto = if h.scheda.scenari() {
        format!("Scenarios: {}", scenari.len())
    } else {
        format!("Playlists: {}", playlist.len())
    };
    testo(&p, tl.p(188.0, 216.0), Align2::RIGHT_CENTER, conto, tl.f(18.0, Peso::Grassetto), BIANCO);
    let ricerca = tl.r(197.0, 199.0, 768.0, 232.0);
    p.rect(ricerca, tl.cr(4.0), FONDO_CAMPO, Stroke::new(1.0, LINEA), StrokeKind::Inside);
    Icona::Lente.disegna(&p, tl.r(203.0, 203.0, 228.0, 228.0), SPENTO);
    campo(ui, tl, tl.r(228.0, 199.0, 736.0, 232.0), &mut h.ricerca, "Search...", 19.0, false);
    if tasto_icona(ui, tl, tl.r(738.0, 201.0, 767.0, 230.0), "pulisci", BLU, Icona::Croce).clicked() {
        h.ricerca.clear();
    }
    let ordine = tl.r(778.0, 199.0, 968.0, 232.0);
    let r_ordine = tasto(ui, tl, ordine, "ordine", FONDO_CAMPO, Some(LINEA));
    testo(&p, tl.p(793.0, 216.0), Align2::LEFT_CENTER, h.ordine.nome(), tl.f(18.0, Peso::Normale), BIANCO);
    let freccia = tl.r(936.0, 199.0, 968.0, 232.0);
    p.rect_filled(freccia.shrink(1.0), tl.cr(3.0), BLU);
    Icona::Giu.disegna(&p, freccia, BIANCO);
    egui::Popup::menu(&r_ordine).show(|ui| {
        ui.set_min_width(tl.n(190.0));
        for o in Ordine::TUTTI {
            if ui.selectable_label(h.ordine == o, o.nome()).clicked() {
                h.ordine = o;
            }
        }
    });

    // Le intestazioni delle colonne.
    let intestazione = tl.f(17.0, Peso::Grassetto);
    let (prima, seconda) = if h.scheda.scenari() { ("Scenario", "Category") } else { ("Playlist", "Author") };
    testo(&p, tl.p(136.0, 247.0), Align2::LEFT_CENTER, prima, intestazione.clone(), LAVANDA);
    testo(&p, tl.p(612.0, 247.0), Align2::LEFT_CENTER, seconda, intestazione.clone(), LAVANDA);
    if h.scheda.scenari() {
        testo(&p, tl.p(895.0, 247.0), Align2::RIGHT_CENTER, "Best", intestazione, LAVANDA);
    } else {
        testo(&p, tl.p(860.0, 247.0), Align2::RIGHT_CENTER, "Runs", intestazione, LAVANDA);
    }

    // L'elenco.
    let elenco = tl.r(61.0, 261.0, 972.0, 966.0);
    let mut figlio = ui.new_child(UiBuilder::new().max_rect(elenco).id_salt("elenco-browser"));
    stile_elenco(&mut figlio, tl);
    let mut togli = None;
    egui::ScrollArea::vertical().id_salt(("browser", h.scheda.nome())).auto_shrink([false, false]).show(
        &mut figlio,
        |ui| {
            if h.scheda.scenari() {
                for (n, s) in scenari.iter().enumerate() {
                    // Con mille scenari si disegnano solo le righe che si vedono: le altre tengono solo il posto
                    // (niente testo, niente ricerca del record nello storico).
                    let posto = vec2(ui.available_width(), tl.n(40.0));
                    if !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, posto)) {
                        ui.allocate_exact_size(posto, Sense::hover());
                        continue;
                    }
                    let a = riga_scenario(ui, tl, n, s, c, info);
                    if a != Azione::Nessuna {
                        azione = a;
                    }
                }
                vuoto_o_avvisi(ui, tl, h.scheda, scenari.is_empty(), info);
            } else {
                for (n, (mia, pl)) in playlist.iter().enumerate() {
                    match riga_playlist(ui, tl, n, pl, *mia, h, info) {
                        RigaPlaylist::Gioca => {
                            h.parti(pl, *mia, info.menu.scenari, seme(info));
                            if let Some(id) = h.prossimo() {
                                c.scenario = id.to_string();
                                azione = Azione::Inizia;
                            }
                        }
                        RigaPlaylist::Togli => togli = Some(pl.nome.clone()),
                        RigaPlaylist::Niente => {}
                    }
                }
                if playlist.is_empty() {
                    let t = if h.scheda == Scheda::PlaylistMie {
                        "No playlists of your own yet: name one below and press +, or add scenarios with +."
                    } else {
                        "No playlist matches the search."
                    };
                    nota(ui, tl, t);
                }
            }
        },
    );
    if let Some(nome) = togli {
        c.playlist.retain(|p| p.nome != nome);
        if h.scelta.as_ref().is_some_and(|s| s.mia && s.nome == nome) {
            h.scelta = None;
        }
    }

    // In fondo: per gli scenari dimensione e velocità dei bersagli, per le playlist il nome di una nuova.
    if h.scheda.scenari() {
        if parametri(ui, tl, c, info) {
            azione = Azione::Impostazioni;
        }
    } else {
        let r = campo(
            ui,
            tl,
            tl.r(60.0, 974.0, 922.0, 1013.0),
            &mut h.nome_nuova,
            "Enter new playlist name...",
            21.0,
            true,
        );
        let invio = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let piu = tasto_icona(ui, tl, tl.r(929.0, 974.0, 968.0, 1013.0), "crea", BLU, Icona::Piu);
        if (piu.on_hover_text("Create the playlist").clicked() || invio)
            && let Some(nome) = crea_playlist(c, &h.nome_nuova, aimpro)
        {
            h.scelta = Some(Scelta { mia: true, nome });
            h.scheda = Scheda::PlaylistMie;
            h.nome_nuova.clear();
        }
    }
    azione
}

fn nota(ui: &mut Ui, tl: Tela, t: &str) {
    ui.add_space(tl.n(10.0));
    ui.horizontal_wrapped(|ui| {
        ui.add_space(tl.n(14.0));
        ui.label(RichText::new(t).font(tl.f(17.0, Peso::Normale)).color(SPENTO));
    });
}

/// Sotto gli scenari: cosa fare se l'elenco è vuoto e gli avvisi dei file di scenario saltati.
fn vuoto_o_avvisi(ui: &mut Ui, tl: Tela, scheda: Scheda, vuoto: bool, info: &InfoHome) {
    if vuoto {
        nota(
            ui,
            tl,
            if scheda == Scheda::ScenariMiei {
                "No scenarios of your own: put .toml files in %APPDATA%\\aimpro\\scenari (see the README)."
            } else {
                "No scenario matches the search."
            },
        );
    }
    if scheda == Scheda::ScenariMiei {
        for a in info.menu.avvisi_scenari {
            ui.add_space(tl.n(6.0));
            ui.label(RichText::new(a).font(tl.f(15.0, Peso::Normale)).color(AVVISO));
        }
    }
}

/// Lo sfondo di una riga, a righe alterne come KovaaK's; azzurro se scelta.
fn fondo_riga(ui: &Ui, tl: Tela, r: Rect, n: usize, scelta: bool, sopra: bool) {
    let p = ui.painter();
    let fascia = r.shrink2(vec2(0.0, tl.n(2.0)));
    if n.is_multiple_of(2) {
        p.rect_filled(fascia, tl.cr(2.0), RIGA_SCURA);
    }
    if scelta {
        p.rect_filled(fascia, tl.cr(2.0), Color32::from_white_alpha(18));
        p.rect_stroke(fascia, tl.cr(2.0), Stroke::new(1.0, PRIMARIO), StrokeKind::Inside);
    } else if sopra {
        p.rect_filled(fascia, tl.cr(2.0), Color32::from_white_alpha(10));
    }
}

/// Una riga degli scenari: stella, play, nome, categoria, record e "+" per le playlist. Un clic sceglie lo
/// scenario (la Leaderboard lo segue), due clic lo giocano.
fn riga_scenario(ui: &mut Ui, tl: Tela, n: usize, s: &Scenario, c: &mut Config, info: &InfoHome) -> Azione {
    let mut azione = Azione::Nessuna;
    let w = ui.available_width();
    let (r, risposta) = ui.allocate_exact_size(vec2(w, tl.n(40.0)), Sense::click());
    fondo_riga(ui, tl, r, n, c.scenario == s.id, risposta.hovered());
    let x = |v: f32| r.left() + tl.n(v - 61.0);
    let y = r.center().y;
    let quadro = |x0: f32| Rect::from_min_size(pos2(x(x0), y - tl.n(15.0)), vec2(tl.n(30.0), tl.n(30.0)));
    let p = ui.painter().clone();

    let preferito = c.preferito(&s.id);
    let stella = ui.interact(quadro(65.0), ui.scope_id().with(("stella", &s.id)), Sense::click());
    Icona::Stella.disegna(&p, quadro(65.0), if preferito { ORO } else { STELLA });
    if stella.on_hover_text("Favorite").clicked() {
        c.cambia_preferito(&s.id);
    }
    let si = interfaccia::si_gioca(&info.menu);
    if tasto_icona(
        ui,
        tl,
        quadro(98.0),
        ("gioca", &s.id),
        if si { GIOCA_RIGA } else { BLU_SPENTO },
        Icona::Gioca,
    )
    .on_hover_text("Play")
    .clicked()
        && interfaccia::si_gioca(&info.menu)
    {
        c.scenario = s.id.clone();
        azione = Azione::Inizia;
    }
    testo_corto(&p, pos2(x(135.0), y), &s.nome, tl.f(20.0, Peso::Normale), BIANCO, tl.n(465.0));
    testo_corto(&p, pos2(x(611.0), y), s.categoria.nome(), tl.f(17.0, Peso::Normale), GRIGIO, tl.n(200.0));
    let record = info
        .storico
        .and_then(|st| st.record_con(&s.id, c.durata_s))
        .map_or("-".into(), |v| punteggio(v, interfaccia::Formato::di(&s.regole)));
    testo(&p, pos2(x(895.0), y), Align2::RIGHT_CENTER, record, tl.f(17.0, Peso::Normale), BIANCO);

    // "+": aggiunge lo scenario a una delle proprie playlist.
    let piu = tasto_icona(ui, tl, quadro(912.0), ("piu", &s.id), BLU, Icona::Piu)
        .on_hover_text("Add to a playlist");
    egui::Popup::menu(&piu).show(|ui| {
        ui.set_min_width(tl.n(240.0));
        ui.label(RichText::new("Add to playlist").color(SPENTO));
        // Fino a 50 playlist: il menu scorre invece di uscire dallo schermo.
        egui::ScrollArea::vertical().id_salt("aggiungi").max_height(tl.n(420.0)).show(ui, |ui| {
            for p in &mut c.playlist {
                let piena = p.voci.len() >= MAX_VOCI && p.voci.last().is_none_or(|v| v.scenario != s.id);
                let b = ui.add_enabled(!piena, egui::Button::new(&p.nome));
                if b.on_disabled_hover_text("60 scenarios at most").clicked() {
                    p.aggiungi(&s.id);
                }
            }
        });
        if c.playlist.len() < MAX_PLAYLIST && ui.button("+ New playlist").clicked() {
            let mut nuova = Playlist::nuova(&nome_libero(c, "My playlist"));
            nuova.aggiungi(&s.id);
            c.playlist.push(nuova);
        }
    });
    let risposta = risposta.on_hover_text(interfaccia::spiegazione(s, c.durata_s));
    if risposta.double_clicked() && interfaccia::si_gioca(&info.menu) {
        c.scenario = s.id.clone();
        azione = Azione::Inizia;
    } else if risposta.clicked() {
        c.scenario = s.id.clone();
    }
    azione
}

enum RigaPlaylist {
    Niente,
    Gioca,
    Togli,
}

/// Una riga delle playlist: stella, play, nome, autore, giri, il cestino per le proprie e la freccia che la
/// apre nel pannello Playlist.
fn riga_playlist(
    ui: &mut Ui,
    tl: Tela,
    n: usize,
    pl: &Playlist,
    mia: bool,
    h: &mut Home,
    info: &InfoHome,
) -> RigaPlaylist {
    let mut esito = RigaPlaylist::Niente;
    let w = ui.available_width();
    let (r, risposta) = ui.allocate_exact_size(vec2(w, tl.n(40.0)), Sense::click());
    let questa = Scelta { mia, nome: pl.nome.clone() };
    let mostrata =
        h.in_corso.as_ref().map(InCorso::scelta).or_else(|| h.scelta.clone()) == Some(questa.clone());
    fondo_riga(ui, tl, r, n, mostrata, risposta.hovered());
    let x = |v: f32| r.left() + tl.n(v - 61.0);
    let y = r.center().y;
    let quadro = |x0: f32| Rect::from_min_size(pos2(x(x0), y - tl.n(15.0)), vec2(tl.n(30.0), tl.n(30.0)));
    let p = ui.painter().clone();
    Icona::Stella.disegna(&p, quadro(65.0), STELLA);
    // Vuota anche se nessuno dei suoi scenari c'è più.
    let vuota = !pl.voci.iter().any(|v| trova(info.menu.scenari, &v.scenario).is_some());
    let si = interfaccia::si_gioca(&info.menu);
    let gioca = tasto_icona(
        ui,
        tl,
        quadro(98.0),
        ("gioca", mia, &pl.nome),
        if vuota || !si { BLU_SPENTO } else { GIOCA_RIGA },
        Icona::Gioca,
    );
    if gioca
        .on_hover_text(if vuota { "Empty playlist: add scenarios with +" } else { "Play the playlist" })
        .clicked()
        && !vuota
        && interfaccia::si_gioca(&info.menu)
    {
        esito = RigaPlaylist::Gioca;
    }
    testo_corto(&p, pos2(x(135.0), y), &pl.nome, tl.f(20.0, Peso::Normale), BIANCO, tl.n(465.0));
    testo(
        &p,
        pos2(x(611.0), y),
        Align2::LEFT_CENTER,
        if mia { "You" } else { "aimpro" },
        tl.f(17.0, Peso::Normale),
        GRIGIO,
    );
    testo(&p, pos2(x(860.0), y), Align2::RIGHT_CENTER, pl.giri(), tl.f(17.0, Peso::Normale), BIANCO);
    if mia {
        // Il cestino chiede conferma: il primo clic lo arma (diventa una spunta), il secondo cancella. Un clic
        // altrove lo disarma.
        let armato = h.da_togliere.as_deref() == Some(pl.nome.as_str());
        let (fondo, icona, aiuto) = if armato {
            (AVVISO, Icona::Spunta, "Click again to delete the playlist")
        } else {
            (BLU, Icona::Cestino, "Delete the playlist")
        };
        let cestino =
            tasto_icona(ui, tl, quadro(875.0), ("togli", &pl.nome), fondo, icona).on_hover_text(aiuto);
        if cestino.clicked() {
            if armato {
                h.da_togliere = None;
                esito = RigaPlaylist::Togli;
            } else {
                h.da_togliere = Some(pl.nome.clone());
            }
        } else if armato && ui.input(|i| i.pointer.any_click()) {
            h.da_togliere = None;
        }
    }
    let apri = tasto_icona(ui, tl, quadro(912.0), ("apri", mia, &pl.nome), BLU, Icona::Carica);
    if apri.on_hover_text("Open it in the Playlist panel").clicked() || risposta.clicked() {
        h.scelta = Some(questa);
    }
    esito
}

/// In fondo al browser: dimensione e velocità dei bersagli, sempre a portata prima di PLAY.
fn parametri(ui: &mut Ui, tl: Tela, c: &mut Config, info: &InfoHome) -> bool {
    let mut cambiato = false;
    let s = trova(info.menu.scenari, &c.scenario).or(info.menu.scenari.first());
    let si_muove = s.is_some_and(|s| s.regole.movimento != TipoMovimento::Fermo);
    let p = ui.painter().clone();
    let y = 993.5;
    let etichetta = tl.f(17.0, Peso::Grassetto);
    testo(&p, tl.p(66.0, y), Align2::LEFT_CENTER, "TARGET SIZE", etichetta.clone(), BIANCO);
    cambiato |= cursore(ui, tl, tl.r(186.0, 976.0, 470.0, 1011.0), "dimensione", &mut c.dimensione, true);
    testo(
        &p,
        tl.p(498.0, y),
        Align2::LEFT_CENTER,
        "TARGET SPEED",
        etichetta,
        if si_muove { BIANCO } else { SPENTO },
    );
    cambiato |= cursore(ui, tl, tl.r(628.0, 976.0, 896.0, 1011.0), "velocita", &mut c.velocita, si_muove);
    let standard_parametri = (Parametri { dimensione: c.dimensione, velocita: c.velocita }).standard();
    if !standard_parametri
        && tasto_icona(ui, tl, tl.r(929.0, 974.0, 968.0, 1013.0), "reset", BLU, Icona::Ricomincia)
            .on_hover_text("Back to 100%")
            .clicked()
    {
        (c.dimensione, c.velocita) = (1.0, 1.0);
        cambiato = true;
    }
    let standard = s.is_none_or(|s| s.regole.parametri_che_valgono(c.parametri()).standard());
    let nota = match (standard, c.variazione.attiva) {
        (true, false) => None,
        (true, true) => Some("Random sensitivity is on: runs are saved but don't set records."),
        (false, _) => Some("Custom size or speed: runs are saved but don't set records."),
    };
    if let Some(n) = nota {
        testo(&p, tl.p(66.0, 1022.0), Align2::LEFT_CENTER, n, tl.f(13.0, Peso::Normale), AVVISO);
    }
    cambiato
}

/// Un cursore in percento, a passi di 5, fra i limiti dei parametri. Vero se è cambiato.
fn cursore(ui: &mut Ui, tl: Tela, r: Rect, id: &str, valore: &mut f64, attivo: bool) -> bool {
    let mut v = (*valore * 100.0).round();
    let risposta = ui
        .scope_builder(UiBuilder::new().max_rect(r).id_salt(id), |ui| {
            let s = ui.style_mut();
            s.spacing.slider_width = r.width() - tl.n(82.0);
            s.spacing.interact_size.y = tl.n(24.0);
            s.spacing.button_padding = vec2(tl.n(18.0), tl.n(8.0));
            s.visuals.selection.bg_fill = GRIGIO;
            s.visuals.widgets.inactive.bg_fill = Color32::from_rgb(71, 69, 74);
            s.text_styles.insert(egui::TextStyle::Body, tl.f(17.0, Peso::Normale));
            s.text_styles.insert(egui::TextStyle::Button, tl.f(17.0, Peso::Normale));
            ui.add_enabled(
                attivo,
                egui::Slider::new(&mut v, LIMITI_PARAMETRO.0 * 100.0..=LIMITI_PARAMETRO.1 * 100.0)
                    .step_by(5.0)
                    .suffix("%")
                    .max_decimals(0),
            )
        })
        .inner;
    let nuovo = (v / 100.0).clamp(LIMITI_PARAMETRO.0, LIMITI_PARAMETRO.1);
    if risposta.changed() && (nuovo - *valore).abs() > 1e-9 {
        *valore = nuovo;
        return true;
    }
    false
}

// ---------------------------------------------------------------- leaderboard

/// Dove sta l'ultimo giro fra tutti, da 0 (il peggiore) a 100 (il migliore), come il "Percentile" di KovaaK's.
pub fn percentile(giri: &[&GiroSalvato], ultimo: f64) -> Option<f64> {
    match giri.len() {
        0 => None,
        1 => Some(100.0),
        n => {
            let sotto = giri.iter().filter(|g| g.punteggio() < ultimo).count() as f64;
            let pari = giri.iter().filter(|g| g.punteggio() == ultimo).count() as f64 - 1.0;
            Some(((sotto + pari.max(0.0) / 2.0) / (n as f64 - 1.0) * 100.0).clamp(0.0, 100.0))
        }
    }
}

fn leaderboard(ui: &mut Ui, tl: Tela, h: &mut Home, c: &Config, info: &InfoHome) {
    let p = ui.painter().clone();
    pannello(&p, tl, tl.r(1100.0, 80.0, 1876.0, 473.0), 62.0, "LEADERBOARDS", Some(Icona::Grafico));
    let Some(s) = trova(info.menu.scenari, &c.scenario).or(info.menu.scenari.first()) else {
        return;
    };
    let formato = interfaccia::Formato::di(&s.regole);
    testo(&p, tl.p(1488.0, 162.0), Align2::CENTER_CENTER, &s.nome, tl.f(22.0, Peso::Grassetto), BIANCO);
    let Some(storico) = info.storico else {
        testo(
            &p,
            tl.p(1488.0, 260.0),
            Align2::CENTER_CENTER,
            "Loading your runs…",
            tl.f(17.0, Peso::Normale),
            SPENTO,
        );
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return;
    };
    let giri = classifica(storico, &s.id, h.solo_standard, c.durata_s);
    let ultimo = giri.iter().max_by_key(|g| g.istante_ms).map(|g| (g.istante_ms, g.punteggio()));
    let piccolo = tl.f(17.0, Peso::Grassetto);
    testo(
        &p,
        tl.p(1122.0, 186.0),
        Align2::LEFT_CENTER,
        format!("Runs: {}", giri.len()),
        piccolo.clone(),
        LAVANDA,
    );
    let med = mediana(&giri).map_or("-".into(), |m| punteggio(m, formato));
    testo(&p, tl.p(1480.0, 186.0), Align2::CENTER_CENTER, format!("Median: {med}"), piccolo.clone(), LAVANDA);
    let pct = ultimo.and_then(|(_, u)| percentile(&giri, u)).map_or("-".into(), |v| format!("{v:.1}"));
    testo(
        &p,
        tl.p(1836.0, 186.0),
        Align2::RIGHT_CENTER,
        format!("Percentile: {pct}"),
        piccolo.clone(),
        LAVANDA,
    );
    for (x, a, t) in [
        (1185.0, Align2::RIGHT_CENTER, "Rank"),
        (1204.0, Align2::LEFT_CENTER, "Date"),
        (1760.0, Align2::RIGHT_CENTER, "Score"),
        (1833.0, Align2::RIGHT_CENTER, "Acc"),
    ] {
        testo(&p, tl.p(x, 205.0), a, t, piccolo.clone(), BIANCO);
    }

    let elenco = tl.r(1120.0, 217.0, 1850.0, 425.0);
    let mut figlio = ui.new_child(UiBuilder::new().max_rect(elenco).id_salt("elenco-leaderboard"));
    stile_elenco(&mut figlio, tl);
    egui::ScrollArea::vertical().id_salt("leaderboard").auto_shrink([false, false]).show(&mut figlio, |ui| {
        let w = ui.available_width();
        for (i, g) in giri.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(w, tl.n(25.5)), Sense::hover());
            let x = |v: f32| r.left() + tl.n(v - 1120.0);
            let pr = ui.painter();
            let recente = Some(g.istante_ms) == ultimo.map(|u| u.0);
            if recente {
                pr.rect_filled(r.shrink2(vec2(tl.n(4.0), tl.n(1.0))), tl.cr(12.0), PRIMARIO);
            } else if i % 2 == 1 {
                pr.rect_filled(r, CornerRadius::ZERO, RIGA_CHIARA);
            }
            let f = tl.f(17.0, Peso::Normale);
            let y = r.center().y;
            let col = if recente { NERO } else { BIANCO };
            let acc = g.precisione.map_or("-".into(), |a| format!("{:.2}%", a * 100.0));
            testo(pr, pos2(x(1185.0), y), Align2::RIGHT_CENTER, i + 1, f.clone(), col);
            testo(pr, pos2(x(1204.0), y), Align2::LEFT_CENTER, &g.data, f.clone(), col);
            testo(
                pr,
                pos2(x(1760.0), y),
                Align2::RIGHT_CENTER,
                punteggio(g.punteggio(), formato),
                f.clone(),
                col,
            );
            testo(pr, pos2(x(1833.0), y), Align2::RIGHT_CENTER, acc, f, col);
        }
        if giri.is_empty() {
            nota(ui, tl, "No runs yet: press PLAY.");
        }
    });

    // La casella come "Friends Only".
    let casella = tl.r(1124.0, 433.0, 1142.0, 451.0);
    let r_casella =
        ui.interact(tl.r(1124.0, 431.0, 1330.0, 453.0), ui.scope_id().with("standard"), Sense::click());
    p.rect_filled(casella, tl.cr(3.0), BIANCO);
    if h.solo_standard {
        Icona::Spunta.disegna(&p, casella, Color32::from_gray(30));
    }
    testo(
        &p,
        tl.p(1148.0, 442.0),
        Align2::LEFT_CENTER,
        "Standard runs only",
        tl.f(16.0, Peso::Normale),
        BIANCO,
    );
    if r_casella
        .on_hover_text(
            "Only runs with standard size and speed and a fixed sensitivity: the ones that set records.",
        )
        .clicked()
    {
        h.solo_standard = !h.solo_standard;
    }
}

// ---------------------------------------------------------------- playlist

fn pannello_playlist(
    ui: &mut Ui,
    tl: Tela,
    h: &mut Home,
    c: &mut Config,
    info: &InfoHome,
    aimpro: &[Playlist],
) -> Azione {
    let mut azione = Azione::Nessuna;
    let p = ui.painter().clone();
    pannello(&p, tl, tl.r(1100.0, 498.0, 1876.0, 1044.0), 53.0, "PLAYLIST", None);
    // Quella in corso o, se non se ne gioca una, quella scelta nel browser.
    // All'inizio quella di riscaldamento, come KovaaK's che mostra sempre una playlist.
    let scelta = h
        .in_corso
        .as_ref()
        .map(InCorso::scelta)
        .or_else(|| h.scelta.clone())
        .or_else(|| aimpro.first().map(|p| Scelta { mia: false, nome: p.nome.clone() }));
    let mostrata = match (&h.in_corso, &scelta) {
        (Some(g), _) => Some(g.playlist.clone()),
        (None, Some(s)) if s.mia => c.playlist.iter().find(|p| p.nome == s.nome).cloned(),
        (None, Some(s)) => aimpro.iter().find(|p| p.nome == s.nome).cloned(),
        (None, None) => None,
    };
    let (Some(scelta), Some(pl)) = (scelta, mostrata) else {
        h.scelta = None;
        testo(
            &p,
            tl.p(1124.0, 573.0),
            Align2::LEFT_CENTER,
            "No playlist",
            tl.f(28.0, Peso::Grassetto),
            BIANCO,
        );
        testo(
            &p,
            tl.p(1124.0, 612.0),
            Align2::LEFT_CENTER,
            "Open one from AIMPRO PLAYLISTS, or build your own with +.",
            tl.f(18.0, Peso::Normale),
            SPENTO,
        );
        return azione;
    };
    testo(&p, tl.p(1124.0, 573.0), Align2::LEFT_CENTER, &pl.nome, tl.f(28.0, Peso::Grassetto), BIANCO);

    // Dove KovaaK's ha lo Share Code: i giri fatti, e la copia fra le proprie playlist.
    let fatti = h.in_corso.as_ref().map_or(0, |g| g.fatti.iter().sum::<u32>());
    testo(&p, tl.p(1122.0, 612.0), Align2::LEFT_CENTER, "Progress:", tl.f(19.0, Peso::Normale), BIANCO);
    let codice = tl.r(1229.0, 598.0, 1525.0, 627.0);
    p.rect_filled(codice, tl.cr(2.0), VERDE_CODICE);
    let progresso =
        format!("{fatti} / {} runs · {}", pl.giri(), if scelta.mia { "by you" } else { "by aimpro" });
    testo(
        &p,
        codice.left_center() + vec2(tl.n(8.0), 0.0),
        Align2::LEFT_CENTER,
        progresso,
        tl.f(18.0, Peso::Grassetto),
        BIANCO,
    );
    let posto = c.playlist.len() < MAX_PLAYLIST;
    let copia = tasto_icona(
        ui,
        tl,
        tl.r(1531.0, 597.0, 1562.0, 628.0),
        "copia",
        if posto { BLU } else { BLU_SPENTO },
        Icona::Copia,
    );
    let aiuto =
        if posto { "Copy it to MY PLAYLISTS (to edit it)" } else { "50 playlists at most: delete one first" };
    if copia.on_hover_text(aiuto).clicked() && c.playlist.len() < MAX_PLAYLIST {
        let mut nuova = pl.clone();
        nuova.nome = nome_libero(c, &format!("{} copy", pl.nome));
        let nome = nuova.nome.clone();
        c.playlist.push(nuova);
        if h.in_corso.is_none() {
            h.scelta = Some(Scelta { mia: true, nome });
        }
        azione = Azione::Impostazioni;
    }

    // L'elenco delle voci, nel riquadro col bordo bianco.
    let riquadro = tl.r(1122.0, 633.0, 1854.0, 980.0);
    p.rect(riquadro, tl.cr(10.0), FONDO_DENTRO, Stroke::new(1.0, LINEA), StrokeKind::Inside);
    let elenco = tl.r(1127.0, 640.0, 1848.0, 974.0);
    let mut figlio = ui.new_child(UiBuilder::new().max_rect(elenco).id_salt("elenco-playlist"));
    stile_elenco(&mut figlio, tl);
    let mut togli = None;
    let mut vai = None;
    let modifica = h.modifica && scelta.mia && h.in_corso.is_none();
    egui::ScrollArea::vertical().id_salt("playlist").auto_shrink([false, false]).show(&mut figlio, |ui| {
        let w = ui.available_width();
        for (i, v) in pl.voci.iter().enumerate() {
            let (r, risposta) = ui.allocate_exact_size(vec2(w, tl.n(29.0)), Sense::click());
            let corso = h.in_corso.as_ref();
            let di_turno = corso.is_some_and(|g| g.indice == i);
            let fatta = corso.is_some_and(|g| g.fatta(i));
            let dopo = corso.is_some() && !fatta && !di_turno;
            let pr = ui.painter();
            let fascia = r.shrink2(vec2(tl.n(1.0), tl.n(1.0)));
            if di_turno {
                pr.rect_stroke(fascia, tl.cr(14.0), Stroke::new(tl.n(1.5), PRIMARIO), StrokeKind::Inside);
            } else if i % 2 == 0 {
                pr.rect_filled(fascia, tl.cr(14.0), RIGA_SCURA);
            }
            if risposta.hovered() {
                pr.rect_filled(fascia, tl.cr(14.0), Color32::from_white_alpha(10));
            }
            let esiste = trova(info.menu.scenari, &v.scenario);
            let nome = esiste.map_or(v.scenario.as_str(), |s| s.nome.as_str());
            let colore = if dopo || esiste.is_none() { SPENTO } else { BIANCO };
            testo(
                pr,
                r.left_center() + vec2(tl.n(6.0), 0.0),
                Align2::LEFT_CENTER,
                nome,
                tl.f(20.0, Peso::Normale),
                colore,
            );
            let stato = if fatta {
                "DONE".to_string()
            } else if let Some(g) = corso.filter(|_| di_turno) {
                format!("{}/{}", g.fatti[i], v.volte)
            } else {
                v.volte.to_string()
            };
            let f = tl.f(15.0, Peso::Grassetto);
            let largo = pr.layout_no_wrap(stato.clone(), f.clone(), BIANCO).size().x + tl.n(8.0);
            let mut destra = r.right() - tl.n(10.0);
            if modifica {
                let x = Rect::from_min_size(
                    pos2(destra - tl.n(22.0), r.center().y - tl.n(11.0)),
                    vec2(tl.n(22.0), tl.n(22.0)),
                );
                if tasto_icona(ui, tl, x, ("togli-voce", i), SPENTO, Icona::Croce)
                    .on_hover_text("Remove")
                    .clicked()
                {
                    togli = Some(i);
                }
                destra -= tl.n(30.0);
            }
            let scatola = Rect::from_min_max(
                pos2(destra - largo.max(tl.n(24.0)), r.top() + tl.n(4.0)),
                pos2(destra, r.bottom() - tl.n(4.0)),
            );
            let pr = ui.painter();
            let bordo = if dopo { SPENTO } else { BIANCO };
            pr.rect_stroke(scatola, tl.cr(3.0), Stroke::new(1.0, bordo), StrokeKind::Inside);
            testo(pr, scatola.center(), Align2::CENTER_CENTER, stato, f, bordo);
            let risposta = if esiste.is_none() {
                risposta.on_hover_text("This scenario is gone: it is skipped")
            } else {
                risposta.on_hover_text("Click to play the playlist from here")
            };
            if risposta.clicked() && esiste.is_some() && !modifica {
                vai = Some(i);
            }
        }
        if pl.voci.is_empty() {
            nota(ui, tl, "Empty: add scenarios from the browser with +.");
        }
    });
    if let Some(i) = togli
        && let Some(q) = c.playlist.iter_mut().find(|q| q.nome == scelta.nome)
    {
        q.voci.remove(i);
        azione = Azione::Impostazioni;
    }

    // I pulsanti in fondo: indietro, ferma o parti, avanti, casuale; a destra ricomincia e modifica.
    let in_corso = h.in_corso.is_some();
    let lato = |x: f32| tl.r(x, 993.0, x + 28.0, 1021.0);
    let vuota = !pl.voci.iter().any(|v| trova(info.menu.scenari, &v.scenario).is_some());
    if tasto_icona(ui, tl, lato(1122.0), "indietro", if in_corso { BLU } else { BLU_SPENTO }, Icona::Indietro)
        .on_hover_text("Previous")
        .clicked()
        && let Some(g) = h.in_corso.as_mut()
    {
        g.indietro();
    }
    if in_corso {
        if tasto_icona(ui, tl, lato(1159.0), "ferma", BLU, Icona::Ferma)
            .on_hover_text("Stop the playlist")
            .clicked()
        {
            h.scelta = h.in_corso.take().map(|g| g.scelta());
        }
    } else if tasto_icona(
        ui,
        tl,
        lato(1159.0),
        "parti",
        if vuota || !interfaccia::si_gioca(&info.menu) { BLU_SPENTO } else { PRIMARIO },
        Icona::Gioca,
    )
    .on_hover_text("Play the playlist")
    .clicked()
        && !vuota
        && interfaccia::si_gioca(&info.menu)
    {
        h.parti(&pl, scelta.mia, info.menu.scenari, seme(info));
        if let Some(id) = h.prossimo() {
            c.scenario = id.to_string();
            azione = Azione::Inizia;
        }
    }
    if tasto_icona(ui, tl, lato(1196.0), "avanti", if in_corso { BLU } else { BLU_SPENTO }, Icona::Avanti)
        .on_hover_text("Next")
        .clicked()
        && let Some(g) = h.in_corso.as_mut()
    {
        g.avanti();
    }
    let mescola = lato(1261.0);
    let r_mescola =
        tasto(ui, tl, mescola, "mescola", if h.casuale { PRIMARIO } else { FONDO_TASTO_SCURO }, Some(LINEA));
    Icona::Mescola.disegna(&p, mescola, sopra(if h.casuale { PRIMARIO } else { FONDO_TASTO_SCURO }));
    if r_mescola.on_hover_text("Random order when the playlist starts").clicked() {
        h.casuale = !h.casuale;
    }
    let aiuto = tl.p(1301.0, 1007.0);
    p.circle_stroke(aiuto, tl.n(6.5), Stroke::new(1.2, GRIGIO));
    testo(&p, aiuto, Align2::CENTER_CENTER, "?", tl.f(11.0, Peso::Grassetto), GRIGIO);
    ui.interact(
        Rect::from_center_size(aiuto, vec2(tl.n(16.0), tl.n(16.0))),
        ui.scope_id().with("aiuto"),
        Sense::hover(),
    )
    .on_hover_text(
        "Shuffle: the playlist starts in a random order. A run counts only on the scenario whose turn it is.",
    );
    if let Some(g) = h.in_corso.as_ref().filter(|g| g.finita()) {
        testo(
            &p,
            tl.p(1330.0, 1007.0),
            Align2::LEFT_CENTER,
            format!("Playlist complete: {} runs", g.playlist.giri()),
            tl.f(17.0, Peso::Grassetto),
            BIANCO,
        );
    }
    if tasto_icona(ui, tl, lato(1784.0), "ricomincia", BLU, Icona::Ricomincia)
        .on_hover_text("Start over")
        .clicked()
        && !vuota
    {
        h.parti(&pl, scelta.mia, info.menu.scenari, seme(info));
        if let Some(id) = h.prossimo() {
            c.scenario = id.to_string();
        }
    }
    let matita = if scelta.mia {
        "Edit: remove scenarios"
    } else {
        "aimpro's playlists can't be edited: copy it first"
    };
    if tasto_icona(
        ui,
        tl,
        lato(1824.0),
        "modifica",
        if !scelta.mia || h.in_corso.is_some() {
            BLU_SPENTO
        } else if h.modifica {
            PRIMARIO
        } else {
            BLU
        },
        Icona::Matita,
    )
    .on_hover_text(matita)
    .clicked()
        && scelta.mia
        && h.in_corso.is_none()
    {
        h.modifica = !h.modifica;
    }
    // Un clic su una voce: la playlist parte (o riparte) da lì.
    if let Some(i) = vai {
        // Senza playlist in corso si parte dalla voce cliccata, saltando come `parti` le voci il cui scenario non
        // c'è più: l'indice si conta fra quelle rimaste.
        let i = if h.in_corso.is_none() {
            let c_e = |v: &playlist::Voce| trova(info.menu.scenari, &v.scenario).is_some();
            h.in_corso = Some(InCorso::nuova(pl.solo_esistenti(info.menu.scenari), scelta.mia));
            pl.voci[..i].iter().filter(|v| c_e(v)).count()
        } else {
            i
        };
        if let Some(g) = h.in_corso.as_mut() {
            g.vai(i);
            if let Some(id) = g.attuale() {
                c.scenario = id.to_string();
            }
        }
    }
    azione
}

/// I giri dello scenario per la Leaderboard, dal migliore: solo quelli standard se `solo_standard`. A parità di
/// punteggio prima il più vecchio (il record l'ha fatto lui).
/// I giri dello scenario dal migliore; con `solo_standard` solo quelli coi parametri standard e lunghi `durata_s`
/// (come il record: un giro da 60 s non si confronta con uno da 30).
pub fn classifica<'a>(
    storico: &'a Storico,
    id: &'a str,
    solo_standard: bool,
    durata_s: f64,
) -> Vec<&'a GiroSalvato> {
    let mut v: Vec<&GiroSalvato> = storico
        .giri_di(id)
        .filter(|g| !solo_standard || (g.standard() && (g.durata_s - durata_s).abs() < 0.5))
        .collect();
    v.sort_by(|a, b| b.punteggio().total_cmp(&a.punteggio()).then(a.istante_ms.cmp(&b.istante_ms)));
    v
}

/// La mediana dei punteggi.
pub fn mediana(v: &[&GiroSalvato]) -> Option<f64> {
    let mut p: Vec<f64> = v.iter().map(|g| g.punteggio()).collect();
    p.sort_by(f64::total_cmp);
    let n = p.len();
    match n {
        0 => None,
        _ if n % 2 == 1 => Some(p[n / 2]),
        _ => Some((p[n / 2 - 1] + p[n / 2]) / 2.0),
    }
}

/// Crea una playlist vuota col nome dato (se non è vuoto, non c'è già e c'è posto); dice il nome usato.
fn crea_playlist(c: &mut Config, nome: &str, di_aimpro: &[Playlist]) -> Option<String> {
    if c.playlist.len() >= MAX_PLAYLIST {
        return None;
    }
    let mut v = c.playlist.clone();
    v.push(Playlist::nuova(nome));
    let v = playlist::normalizzate(v, di_aimpro);
    (v.len() > c.playlist.len()).then(|| {
        let nome = v.last().map(|p| p.nome.clone()).unwrap_or_default();
        c.playlist = v;
        nome
    })
}

/// Un nome libero per una playlist nuova: "My playlist", "My playlist 2"…
fn nome_libero(c: &Config, base: &str) -> String {
    let base: String = base.chars().take(34).collect();
    (1..)
        .map(|i| if i == 1 { base.clone() } else { format!("{base} {i}") })
        .find(|n| !c.playlist.iter().any(|p| p.nome.eq_ignore_ascii_case(n)))
        .unwrap_or_default()
}

/// Il primo avvio: una pagina sola con gioco, sensibilità e DPI, poi la home.
pub fn benvenuto(ui: &mut Ui, c: &mut Config) -> Azione {
    interfaccia::scheda(ui, "benvenuto", |ui| {
        let mut azione = Azione::Nessuna;
        ui.label(RichText::new("Benvenuto in aimpro").size(26.0).strong());
        ui.label(
            RichText::new("Scegli il gioco da cui prendi la sensibilità: la visuale girerà come lì.")
                .color(SPENTO),
        );
        ui.add_space(6.0);
        egui::Grid::new("benvenuto").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            if interfaccia::righe_sensibilita(ui, c, false) {
                azione = Azione::Impostazioni;
            }
        });
        ui.add_space(6.0);
        if interfaccia::pulsante(ui, "Inizia", true) {
            c.primo_avvio_fatto = true;
            azione = Azione::Impostazioni;
        }
        azione
    })
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::scenari::di_aimpro;
    use crate::storico::test::{cartella_di_prova, giro_di_prova, ora};

    #[test]
    fn la_ricerca_trova_per_nome_e_categoria_senza_badare_a_maiuscole() {
        let s = di_aimpro();
        let c = Config::default();
        let id = |v: Vec<&Scenario>| v.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(id(filtra(&s, "WHISPH", Ordine::Categoria, &c)), ["whisphere"]);
        assert_eq!(filtra(&s, "", Ordine::Categoria, &c).len(), 25);
        assert_eq!(filtra(&s, "smooth tracking", Ordine::Categoria, &c).len(), 4);
        assert!(filtra(&s, "nessuno così", Ordine::Categoria, &c).is_empty());
        assert!(semplice("Velocità").contains("velocita"));
    }

    #[test]
    fn gli_ordini_del_browser() {
        let s = di_aimpro();
        let mut c = Config::default();
        let nomi =
            |o: Ordine, c: &Config| filtra(&s, "", o, c).iter().map(|s| s.nome.clone()).collect::<Vec<_>>();
        let az = nomi(Ordine::TitoloAz, &c);
        let mut atteso = az.clone();
        atteso.sort_by_key(|n| n.to_lowercase());
        assert_eq!(az, atteso);
        let mut za = nomi(Ordine::TitoloZa, &c);
        za.reverse();
        assert_eq!(za, az);
        assert_eq!(nomi(Ordine::Categoria, &c)[0], "1wall6targets TE");
        c.cambia_preferito("smoothbot");
        c.cambia_preferito("tile-frenzy");
        let pref = nomi(Ordine::Preferiti, &c);
        assert_eq!(pref[..2], ["Tile Frenzy", "SmoothBot"], "i preferiti prima, nell'ordine della libreria");
        assert_eq!(pref[2], "1wall6targets TE");
    }

    #[test]
    fn la_leaderboard_ordina_dal_migliore_e_puo_tenere_solo_i_giri_standard() {
        let d = cartella_di_prova("home-leaderboard");
        let mut st = Storico::carica(d.clone());
        let id = crate::storico::SCATTO;
        for (i, colpi) in [30u32, 45, 38, 45].into_iter().enumerate() {
            let mut g = giro_di_prova(colpi, 1_000 + i as i64);
            if i == 2 {
                g.parametri.dimensione = 1.5;
            }
            st.aggiungi(g, ora(i as u16)).1.unwrap();
        }
        let tutti = classifica(&st, id, false, 30.0);
        let p: Vec<f64> = tutti.iter().map(|g| g.punteggio()).collect();
        assert_eq!(p, [45.0, 45.0, 38.0, 30.0]);
        assert!(tutti[0].istante_ms < tutti[1].istante_ms, "a pari punti prima il più vecchio");
        // Un giro da 60 s non entra nella classifica standard da 30, e da solo fa quella da 60.
        let mut lungo = giro_di_prova(50, 2_000);
        lungo.durata_s = 60.0;
        st.aggiungi(lungo, ora(9)).1.unwrap();
        assert_eq!(classifica(&st, id, true, 60.0).len(), 1);
        assert_eq!(classifica(&st, id, false, 30.0).len(), 5);
        let tutti =
            classifica(&st, id, false, 30.0).into_iter().filter(|g| g.durata_s < 31.0).collect::<Vec<_>>();
        let standard = classifica(&st, id, true, 30.0);
        assert_eq!(standard.len(), 3);
        assert_eq!(mediana(&standard), Some(45.0));
        assert_eq!(mediana(&tutti), Some(41.5));
        assert_eq!(mediana(&[]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn creare_una_playlist_vuole_un_nome_nuovo() {
        let aimpro = playlist::di_aimpro(&di_aimpro());
        let mut c = Config::default();
        assert_eq!(crea_playlist(&mut c, "  Riscaldo  ", &aimpro), Some("Riscaldo".into()));
        assert_eq!(crea_playlist(&mut c, "riscaldo", &aimpro), None, "c'è già");
        assert_eq!(crea_playlist(&mut c, "Warmup", &aimpro), None, "è di aimpro");
        assert_eq!(crea_playlist(&mut c, "   ", &aimpro), None);
        assert_eq!(c.playlist.len(), 1);
        assert_eq!(nome_libero(&c, "My playlist"), "My playlist");
        c.playlist.push(Playlist::nuova("My playlist"));
        assert_eq!(nome_libero(&c, "My playlist"), "My playlist 2");
    }

    #[test]
    fn il_percentile_dice_dove_sta_l_ultimo_giro() {
        let d = cartella_di_prova("home-percentile");
        let mut st = Storico::carica(d.clone());
        for (i, colpi) in [10u32, 20, 30, 40, 50].into_iter().enumerate() {
            st.aggiungi(giro_di_prova(colpi, 1_000 + i as i64), ora(i as u16)).1.unwrap();
        }
        let g = classifica(&st, crate::storico::SCATTO, false, 30.0);
        assert_eq!(percentile(&g, 50.0), Some(100.0));
        assert_eq!(percentile(&g, 10.0), Some(0.0));
        assert_eq!(percentile(&g, 30.0), Some(50.0));
        assert_eq!(percentile(&g[..1], 10.0), Some(100.0));
        assert_eq!(percentile(&[], 10.0), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn una_playlist_salta_gli_scenari_che_non_ci_sono_piu() {
        let s = di_aimpro();
        let mut p = Playlist::nuova("Mista");
        p.aggiungi(&s[0].id);
        p.aggiungi("tolto");
        p.aggiungi(&s[1].id);
        let mut h = Home::default();
        h.parti(&p, true, &s, 1);
        assert_eq!(h.in_corso.as_ref().unwrap().playlist.voci.len(), 2);
        h.giro_finito(&s[0].id);
        assert_eq!(h.prossimo(), Some(s[1].id.as_str()), "la voce tolta non blocca la playlist");
    }

    #[test]
    fn la_playlist_in_corso_conta_i_giri_e_dice_il_prossimo() {
        let s = di_aimpro();
        let p = playlist::di_aimpro(&s).remove(0);
        let mut h = Home { in_corso: Some(InCorso::nuova(p.clone(), false)), ..Home::default() };
        assert_eq!(h.prossimo(), Some(p.voci[0].scenario.as_str()));
        h.giro_finito(&p.voci[0].scenario);
        assert_eq!(h.prossimo(), Some(p.voci[1].scenario.as_str()));
        h.giro_finito("altro");
        assert_eq!(h.prossimo(), Some(p.voci[1].scenario.as_str()));
    }
}
