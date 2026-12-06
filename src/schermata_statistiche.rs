//! La pagina Statistiche della home: andamento nel tempo, giorni e settimane, punti deboli, elenco dei giri e dettaglio di un
//! giro. Disegnata con egui fuori dal giro; i conti stanno in `statistiche.rs` e si rifanno solo quando cambiano
//! scenario, periodo o giri (o passa un minuto, per i periodi che finiscono adesso), non a ogni frame.

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, vec2};

use crate::interfaccia::{ACCENTO, AVVISO, Azione, TENUE};
use crate::registro::Bersaglio;
use crate::scenari::Scenario;
use crate::statistiche::{
    self, COLPI_MINIMI, Direzione, FASCE, FINESTRA_MEDIA, Giorno, Gruppi, Gruppo, Media, Periodo,
    PuntiDeboli, Sessione, Settimane, Sintesi, Statistiche, media_mobile, per_giorno, punti_deboli, sessione,
    settimane, testo_punteggio,
};
use crate::storico::{GiroSalvato, PREDEFINITO};

const LARGHEZZA: f32 = 900.0;
/// Spazio lasciato sotto il contenuto che scorre, per la riga dei file saltati e i pulsanti.
const SOTTO: f32 = 56.0;
const CHIARO: Color32 = Color32::from_rgb(216, 217, 220);
/// Punti al massimo in un grafico: oltre, i giri vicini si mediano (più di uno per pixel non si distingue).
pub const PUNTI_GRAFICO: usize = 300;
/// Giorni mostrati nella tabella giorno per giorno.
pub const GIORNI_MOSTRATI: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheda {
    Andamento,
    Giorni,
    PuntiDeboli,
    Giri,
}

impl Scheda {
    const TUTTE: [Scheda; 4] = [Scheda::Andamento, Scheda::Giorni, Scheda::PuntiDeboli, Scheda::Giri];

    fn nome(self) -> &'static str {
        match self {
            Scheda::Andamento => "Andamento",
            Scheda::Giorni => "Per giorno",
            Scheda::PuntiDeboli => "Punti deboli",
            Scheda::Giri => "Giri",
        }
    }
}

/// Un giro aperto dall'elenco: la sua sintesi e, se il file si legge, il giro intero con i suoi gruppi.
pub struct Dettaglio {
    sintesi: Sintesi,
    giro: Option<(GiroSalvato, Gruppi)>,
}

/// Una serie di un grafico, già ridotta: i valori e la loro media mobile.
struct Serie {
    valori: Vec<Option<f64>>,
    media: Vec<Option<f64>>,
}

impl Serie {
    fn nuova(valori: Vec<Option<f64>>) -> Self {
        let media = media_mobile(&valori, FINESTRA_MEDIA);
        Serie { valori: riduci(&valori, PUNTI_GRAFICO), media: riduci(&media, PUNTI_GRAFICO) }
    }
}

/// I conti della schermata per uno scenario e un periodo.
struct Calcolo {
    chiave: (String, Periodo, u64, i64),
    /// Gli scenari da scegliere: id, nome con il numero dei giri.
    scenari: Vec<(String, String)>,
    nome: String,
    tracking: bool,
    /// Ci sono giri dello scenario (in tutto lo storico)?
    ha_giri: bool,
    /// I giri del periodo, indici in `Statistiche`, dal più vecchio, anche quelli coi parametri cambiati o la sensibilità a caso.
    indici: Vec<usize>,
    /// Quanti giri del periodo hanno i parametri cambiati o la sensibilità a caso (fuori da record, grafici e confronti).
    cambiati: usize,
    record: Option<f64>,
    sessione: Sessione,
    punteggi: Serie,
    precisioni: Serie,
    tempi: Serie,
    giorni: Vec<Giorno>,
    giorni_totali: usize,
    settimane: Option<Settimane>,
    deboli: PuntiDeboli,
}

impl Calcolo {
    fn nuovo(
        s: &Statistiche,
        noti: &[Scenario],
        chiave: (String, Periodo, u64, i64),
        adesso_ms: i64,
        avvio_ms: i64,
    ) -> Self {
        let (scenario, periodo) = (&chiave.0, chiave.1);
        let tutti = s.giri(scenario, Periodo::Tutto, adesso_ms);
        let indici = s.indici(scenario, periodo, adesso_ms);
        let del_periodo: Vec<&Sintesi> = indici.iter().map(|&i| s.giro(i)).collect();
        let giri: Vec<&Sintesi> = del_periodo.iter().copied().filter(|g| g.standard).collect();
        let standard: Vec<&Sintesi> = tutti.iter().copied().filter(|g| g.standard).collect();
        let mut giorni = per_giorno(&giri);
        let giorni_totali = giorni.len();
        giorni.truncate(GIORNI_MOSTRATI);
        // Gli scenari caricati, poi quelli che stanno solo nello storico (tolti dalla cartella), col loro id.
        let conti = s.conta_per_scenario();
        let quanti = |id: &str| conti.iter().find(|(x, _)| x == id).map_or(0, |(_, n)| *n);
        let mut scenari: Vec<(String, String, bool)> =
            // Gli scenari di KovaaK's contano punti, non una percentuale (niente tetto a 100 nel grafico).
            noti.iter()
                .map(|x| (x.id.clone(), x.nome.clone(), x.regole.tracking() && x.regole.kovaaks.is_none()))
                .collect();
        for (id, _) in &conti {
            if !scenari.iter().any(|(x, _, _)| x == id) {
                let tracking = s.giri(id, Periodo::Tutto, adesso_ms).first().is_some_and(|g| g.tracking);
                scenari.push((id.clone(), id.clone(), tracking));
            }
        }
        let (nome, tracking) = scenari
            .iter()
            .find(|(id, _, _)| id == scenario)
            .map_or((scenario.clone(), tutti.first().is_some_and(|g| g.tracking)), |(_, n, t)| {
                (n.clone(), *t)
            });
        Calcolo {
            scenari: scenari.iter().map(|(id, n, _)| (id.clone(), format!("{n} ({})", quanti(id)))).collect(),
            nome,
            tracking,
            ha_giri: !tutti.is_empty(),
            cambiati: del_periodo.len() - giri.len(),
            record: statistiche::record(&standard),
            sessione: sessione(&tutti, avvio_ms),
            punteggi: Serie::nuova(giri.iter().map(|g| Some(g.punteggio)).collect()),
            precisioni: Serie::nuova(giri.iter().map(|g| g.precisione.map(|p| p * 100.0)).collect()),
            tempi: Serie::nuova(giri.iter().map(|g| g.tempo_medio_ms).collect()),
            giorni,
            giorni_totali,
            settimane: settimane(&standard, adesso_ms),
            deboli: punti_deboli(&giri),
            indici,
            chiave,
        }
    }
}

/// Cosa si sta guardando nella schermata: resta finché aimpro è aperto.
pub struct Vista {
    pub scheda: Scheda,
    pub scenario: String,
    pub periodo: Periodo,
    pub dettaglio: Option<Dettaglio>,
    calcolo: Option<Calcolo>,
}

impl Default for Vista {
    fn default() -> Self {
        Vista {
            scheda: Scheda::Andamento,
            scenario: PREDEFINITO.to_string(),
            periodo: Periodo::Tutto,
            dettaglio: None,
            calcolo: None,
        }
    }
}

impl Vista {
    /// Una vista che si apre sullo scenario dato.
    pub fn di(scenario: String) -> Self {
        Vista { scenario, ..Vista::default() }
    }

    /// I conti per lo scenario e il periodo scelti, rifatti solo se qualcosa è cambiato.
    fn aggiorna(&mut self, s: &Statistiche, noti: &[Scenario], adesso_ms: i64, avvio_ms: i64) {
        let chiave = (self.scenario.clone(), self.periodo, s.versione, adesso_ms.div_euclid(60_000));
        if self.calcolo.as_ref().is_some_and(|c| c.chiave == chiave) {
            return;
        }
        self.calcolo = Some(Calcolo::nuovo(s, noti, chiave, adesso_ms, avvio_ms));
    }
}

/// Riduce una serie a `massimo` punti al più, con la media dei valori presenti di ogni tratto.
pub fn riduci(valori: &[Option<f64>], massimo: usize) -> Vec<Option<f64>> {
    let n = valori.len();
    if n <= massimo.max(1) {
        return valori.to_vec();
    }
    (0..massimo)
        .map(|k| {
            let tratto = &valori[k * n / massimo..(k + 1) * n / massimo];
            let presenti: Vec<f64> = tratto.iter().flatten().copied().collect();
            (!presenti.is_empty()).then(|| presenti.iter().sum::<f64>() / presenti.len() as f64)
        })
        .collect()
}

/// Una media di punteggi: al decimo, con la percentuale nel tracking.
fn media(tracking: bool, m: f64) -> String {
    if tracking { format!("{m:.1}%") } else { format!("{m:.1}") }
}

fn percentuale(p: Option<f64>) -> String {
    p.map_or("-".to_string(), |p| format!("{:.1}%", p * 100.0))
}

fn millisecondi(t: Option<f64>) -> String {
    t.map_or("-".to_string(), |t| format!("{t:.0} ms"))
}

fn decimale(v: Option<f64>) -> String {
    v.map_or("-".to_string(), |v| format!("{v:.2}"))
}

fn piccolo(t: impl Into<String>) -> RichText {
    RichText::new(t).size(13.0).color(TENUE)
}

fn titoletto(ui: &mut Ui, t: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(t).size(16.0).strong());
}

/// Il valore in cima a un grafico: un po' sopra il massimo, arrotondato a un numero tondo.
pub fn cima(massimo: f64) -> f64 {
    let m = (massimo * 1.1).max(1e-9);
    let mezzo = 10f64.powf(m.log10().floor()) / 2.0;
    (m / mezzo).ceil() * mezzo
}

/// Lo sfondo, le righe e i valori dell'asse di un grafico; dice il rettangolo dei dati e la funzione dell'altezza.
fn assi(
    ui: &mut Ui,
    altezza: f32,
    alto: f64,
    testo: impl Fn(f64) -> String,
) -> (egui::Response, egui::Painter, Rect, impl Fn(f64) -> f32) {
    let (area, risposta) = ui.allocate_exact_size(vec2(ui.available_width(), altezza), Sense::hover());
    let p = ui.painter_at(area);
    p.rect_filled(area, CornerRadius::same(8), Color32::from_white_alpha(6));
    let dentro = Rect::from_min_max(area.min + vec2(56.0, 12.0), area.max - vec2(14.0, 12.0));
    let y = move |v: f64| dentro.bottom() - (v / alto) as f32 * dentro.height();
    for v in [0.0, alto / 2.0, alto] {
        p.line_segment(
            [Pos2::new(dentro.left(), y(v)), Pos2::new(dentro.right(), y(v))],
            Stroke::new(1.0, Color32::from_white_alpha(14)),
        );
        p.text(
            Pos2::new(dentro.left() - 8.0, y(v)),
            Align2::RIGHT_CENTER,
            testo(v),
            FontId::proportional(12.0),
            TENUE,
        );
    }
    (risposta, p, dentro, y)
}

/// Un grafico a linee: un punto per giro (in arancione), la media mobile (in chiaro) e, se c'è, una linea
/// tratteggiata (il record). `tetto` è il valore più alto possibile (100 per una percentuale).
fn grafico(
    ui: &mut Ui,
    serie: &Serie,
    linea: Option<(f64, String)>,
    tetto: Option<f64>,
    testo: impl Fn(f64) -> String,
) {
    let massimo =
        serie.valori.iter().flatten().copied().chain(linea.as_ref().map(|l| l.0)).fold(0.0, f64::max);
    let alto = tetto.map_or(cima(massimo), |t| cima(massimo).min(t));
    let (_, p, dentro, y) = assi(ui, 130.0, alto, testo);
    if let Some((v, nome)) = linea {
        let yr = y(v);
        p.extend(Shape::dashed_line(
            &[Pos2::new(dentro.left(), yr), Pos2::new(dentro.right(), yr)],
            Stroke::new(1.5, CHIARO),
            6.0,
            4.0,
        ));
        p.text(
            Pos2::new(dentro.right(), yr - 4.0),
            Align2::RIGHT_BOTTOM,
            nome,
            FontId::proportional(12.0),
            CHIARO,
        );
    }
    // Con pochi giri i punti si allargano su tutto il grafico, il più recente sempre a destra.
    let n = serie.valori.len();
    let passo = dentro.width() / n.saturating_sub(1).max(1) as f32;
    let x = |i: usize| if n == 1 { dentro.right() } else { dentro.left() + passo * i as f32 };
    let linee = |v: &[Option<f64>]| -> Vec<Pos2> {
        v.iter().enumerate().filter_map(|(i, v)| v.map(|v| Pos2::new(x(i), y(v)))).collect()
    };
    let punti = linee(&serie.valori);
    if punti.len() > 1 {
        p.add(Shape::line(punti.clone(), Stroke::new(1.5, ACCENTO)));
    }
    if n <= 60 {
        for q in &punti {
            p.circle_filled(*q, 3.0, ACCENTO);
        }
    }
    let m = linee(&serie.media);
    if m.len() > 1 {
        p.add(Shape::line(m, Stroke::new(2.0, CHIARO)));
    }
}

/// Una tabella semplice: intestazione in grigio e righe; `evidenzia` è la riga da colorare.
fn tabella(ui: &mut Ui, id: &str, intestazione: &[&str], righe: &[Vec<String>], evidenzia: Option<usize>) {
    egui::Grid::new(id).num_columns(intestazione.len()).spacing([28.0, 6.0]).show(ui, |ui| {
        for t in intestazione {
            ui.label(piccolo(*t));
        }
        ui.end_row();
        for (i, r) in righe.iter().enumerate() {
            for c in r {
                let t = RichText::new(c).size(14.0);
                ui.label(if evidenzia == Some(i) { t.color(ACCENTO).strong() } else { t });
            }
            ui.end_row();
        }
    });
}

fn righe_gruppi(gruppi: impl Iterator<Item = (&'static str, Gruppo)>) -> Vec<Vec<String>> {
    gruppi
        .map(|(nome, g)| {
            vec![
                nome.to_string(),
                g.colpi.to_string(),
                millisecondi(g.tempo_medio()),
                decimale(g.overshoot_per_bersaglio()),
            ]
        })
        .collect()
}

const INTESTAZIONE_GRUPPI: [&str; 4] = ["", "Colpi", "Tempo medio", "Overshoot per bersaglio"];

fn tabelle_gruppi(ui: &mut Ui, id: &str, g: &Gruppi, dir: Option<Direzione>, fascia: Option<usize>) {
    if g.ha_direzioni() {
        titoletto(ui, "Per direzione");
        let righe = righe_gruppi(Direzione::TUTTE.iter().map(|d| (d.nome(), g.direzione(*d))));
        let evidenzia = dir.and_then(|d| Direzione::TUTTE.iter().position(|x| *x == d));
        tabella(ui, &format!("{id} direzioni"), &INTESTAZIONE_GRUPPI, &righe, evidenzia);
    } else {
        ui.label(piccolo(
            "Per direzione: questi giri sono stati salvati prima che aimpro registrasse la direzione dei bersagli.",
        ));
    }
    titoletto(ui, "Per distanza dal bersaglio precedente");
    let righe = righe_gruppi(FASCE.iter().enumerate().map(|(f, (_, nome))| (*nome, g.distanza(f))));
    tabella(ui, &format!("{id} distanze"), &INTESTAZIONE_GRUPPI, &righe, fascia);
}

fn andamento(ui: &mut Ui, c: &Calcolo, tracking: bool) {
    egui::Grid::new("riassunto").num_columns(2).spacing([40.0, 8.0]).show(ui, |ui| {
        ui.label("Record");
        ui.label(RichText::new(c.record.map_or("-".to_string(), |r| testo_punteggio(tracking, r))).strong());
        ui.end_row();
        ui.label("Da quando hai aperto aimpro");
        let s = &c.sessione;
        let testo = match (s.media, s.migliore) {
            (Some(m), Some(b)) => format!(
                "{} {}, media {}, migliore {}",
                s.giri,
                if s.giri == 1 { "giro" } else { "giri" },
                media(tracking, m),
                testo_punteggio(tracking, b)
            ),
            _ if s.cambiati > 0 => "nessun giro coi parametri standard e la sensibilità fissa".to_string(),
            _ => "nessun giro".to_string(),
        };
        ui.label(RichText::new(testo).strong());
        ui.end_row();
        ui.label("Giri nel periodo");
        let giri = if c.cambiati > 0 {
            format!(
                "{}, di cui {} coi parametri cambiati o la sensibilità a caso (fuori da record, grafici e confronti)",
                c.indici.len(),
                c.cambiati
            )
        } else {
            c.indici.len().to_string()
        };
        ui.label(RichText::new(giri).strong());
        ui.end_row();
    });
    let ridotti = if c.indici.len() > PUNTI_GRAFICO {
        format!(" Con {} giri ogni punto è la media di giri vicini.", c.indici.len())
    } else {
        String::new()
    };
    ui.label(piccolo(format!(
        "Un punto per giro, dal più vecchio a sinistra; la linea chiara è la media degli ultimi {FINESTRA_MEDIA} giri.{ridotti}"
    )));
    titoletto(ui, "Punteggio");
    let record = c.record.map(|r| (r, format!("record {}", testo_punteggio(tracking, r))));
    let tetto = c.tracking.then_some(100.0);
    grafico(ui, &c.punteggi, record, tetto, |v| testo_punteggio(tracking, v));
    if tracking {
        // Nel tracking non ci sono colpi: niente precisione né tempo per bersaglio.
        return;
    }
    titoletto(ui, "Precisione");
    grafico(ui, &c.precisioni, None, Some(100.0), |v| format!("{v:.0}%"));
    titoletto(ui, "Tempo medio per bersaglio");
    grafico(ui, &c.tempi, None, None, |v| format!("{v:.0} ms"));
}

fn giorni(ui: &mut Ui, c: &Calcolo, tracking: bool) {
    titoletto(ui, "Questa settimana e quella prima");
    match &c.settimane {
        Some(s) => {
            let g = |n: usize| if n == 1 { "giro" } else { "giri" };
            ui.label(format!(
                "Ultimi 7 giorni: media {} in {} {}. I 7 giorni prima: media {} in {} {}.",
                media(tracking, s.media_questa),
                s.giri_questa,
                g(s.giri_questa),
                media(tracking, s.media_prima),
                s.giri_prima,
                g(s.giri_prima),
            ));
            if let Some(m) = s.miglioramento() {
                let (testo, colore) = if m >= 0.0 {
                    (format!("Miglioramento: +{m:.1}%"), ACCENTO)
                } else {
                    (format!("Peggioramento: {m:.1}%"), AVVISO)
                };
                ui.label(RichText::new(testo).size(16.0).strong().color(colore));
            }
        }
        None => {
            ui.label(piccolo("Servono giri sia negli ultimi 7 giorni sia nei 7 giorni prima."));
        }
    }
    titoletto(ui, "Giorno per giorno");
    let righe: Vec<Vec<String>> = c
        .giorni
        .iter()
        .map(|d| {
            vec![
                d.giorno.clone(),
                d.giri.to_string(),
                media(tracking, d.media),
                testo_punteggio(tracking, d.migliore),
            ]
        })
        .collect();
    tabella(ui, "giorni", &["Giorno", "Giri", "Media", "Migliore"], &righe, None);
    if c.giorni_totali > c.giorni.len() {
        ui.label(piccolo(format!("Gli ultimi {} giorni con almeno un giro.", c.giorni.len())));
    }
}

fn righe_medie(a: &Media, b: &Media, tracking: bool) -> [Vec<String>; 4] {
    [
        vec!["Punteggio medio".to_string(), media(tracking, a.punteggio), media(tracking, b.punteggio)],
        vec!["Precisione".to_string(), percentuale(a.precisione), percentuale(b.precisione)],
        vec!["Tempo medio".to_string(), millisecondi(a.tempo_medio_ms), millisecondi(b.tempo_medio_ms)],
        vec![
            "Overshoot per bersaglio".to_string(),
            decimale(a.overshoot_per_bersaglio),
            decimale(b.overshoot_per_bersaglio),
        ],
    ]
}

fn deboli(ui: &mut Ui, p: &PuntiDeboli, tracking: bool) {
    let t = p.gruppi.tutti();
    if t.colpi == 0 {
        ui.label(piccolo("Nel periodo non ci sono bersagli registrati uno per uno."));
    } else {
        titoletto(ui, "In breve");
        if let Some((d, ritardo)) = p.direzione_peggiore {
            ui.label(format!(
                "La direzione più lenta è {}: {ritardo:.0} ms in più della media, a parità di distanza dal bersaglio \
                 precedente.",
                d.nome()
            ));
        } else if p.gruppi.ha_direzioni() {
            ui.label(piccolo(format!(
                "Per confrontare le direzioni servono almeno {COLPI_MINIMI} colpi in due direzioni diverse."
            )));
        }
        if let Some(f) = p.fascia_peggiore {
            ui.label(format!(
                "Rispetto ai tuoi giri migliori perdi di più sui bersagli {}: {:.0} ms contro {:.0} ms (+{:.0}%).",
                SUI_BERSAGLI[f.fascia],
                f.altri_ms,
                f.migliori_ms,
                f.scarto()
            ));
        }
        ui.label(format!(
            "Overshoot: {} per bersaglio; il {} dei bersagli ne ha almeno uno.",
            decimale(t.overshoot_per_bersaglio()),
            percentuale(t.quota_con_overshoot()).replace(".0%", "%")
        ));
        tabelle_gruppi(
            ui,
            "deboli",
            &p.gruppi,
            p.direzione_peggiore.map(|d| d.0),
            p.fascia_peggiore.map(|f| f.fascia),
        );
    }
    titoletto(ui, "I giri migliori contro gli altri");
    match &p.migliori {
        Some((a, b)) => {
            let righe = righe_medie(a, b, tracking);
            let (ta, tb) = (format!("Migliori ({} giri)", a.giri), format!("Altri ({} giri)", b.giri));
            tabella(ui, "migliori", &["", &ta, &tb], &righe, None);
            ui.label(piccolo("I migliori sono il quinto dei giri del periodo con il punteggio più alto."));
        }
        None => {
            ui.label(piccolo("Servono almeno due giri nel periodo."));
        }
    }
}

/// Le fasce di distanza come si dicono in una frase ("sui bersagli ...").
const SUI_BERSAGLI: [&str; 4] = ["vicini, fino a 20°", "a 20-35°", "a 35-50°", "oltre 50°"];

/// Colonne dell'elenco dei giri: titolo e larghezza.
const COLONNE: [(&str, f32); 8] = [
    ("Data", 150.0),
    ("Punteggio", 80.0),
    ("Errori", 60.0),
    ("Precisione", 90.0),
    ("Tempo medio", 100.0),
    ("Overshoot", 80.0),
    ("Sensibilità", 130.0),
    ("Parametri", 110.0),
];

/// Una riga dell'elenco, che si clicca tutta; vera se cliccata.
fn riga(ui: &mut Ui, celle: [String; 8], intestazione: bool) -> bool {
    let larghezza: f32 = COLONNE.iter().map(|c| c.1).sum();
    let senso = if intestazione { Sense::hover() } else { Sense::click() };
    let (rect, r) = ui.allocate_exact_size(vec2(larghezza, 24.0), senso);
    let p = ui.painter_at(rect);
    if r.hovered() && !intestazione {
        p.rect_filled(rect, CornerRadius::same(4), Color32::from_white_alpha(14));
    }
    let mut x = rect.left();
    for ((_, w), testo) in COLONNE.iter().zip(celle) {
        p.text(
            Pos2::new(x + w / 2.0, rect.center().y),
            Align2::CENTER_CENTER,
            testo,
            FontId::proportional(13.0),
            if intestazione { TENUE } else { CHIARO },
        );
        x += w;
    }
    r.clicked()
}

/// L'elenco dei giri del periodo, il più recente in alto; dice l'indice del giro cliccato.
fn elenco(ui: &mut Ui, s: &Statistiche, indici: &[usize], tracking: bool, altezza: f32) -> Option<usize> {
    ui.label(piccolo("Clic su un giro per vederne il dettaglio."));
    riga(ui, COLONNE.map(|(t, _)| t.to_string()), true);
    let mut aperto = None;
    egui::ScrollArea::vertical()
        .id_salt("elenco giri")
        .max_height(altezza - 50.0)
        .auto_shrink([false, false])
        .show_rows(ui, 24.0, indici.len(), |ui, righe| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in righe {
                let indice = indici[indici.len() - 1 - i];
                let g = s.giro(indice);
                let senza = |t: String| if g.tracking { "-".to_string() } else { t };
                let celle = [
                    g.data.clone(),
                    testo_punteggio(tracking, g.punteggio),
                    senza(g.errori.to_string()),
                    percentuale(g.precisione),
                    millisecondi(g.tempo_medio_ms),
                    senza(g.overshoot.to_string()),
                    g.sensibilita.clone(),
                    g.parametri.clone().unwrap_or_else(|| "standard".to_string()),
                ];
                if riga(ui, celle, false) {
                    aperto = Some(indice);
                }
            }
        });
    aperto
}

/// Le barre dei tempi di ogni bersaglio, in chiaro quelli con almeno un overshoot; col mouse sopra una barra, i suoi
/// numeri.
fn barre(ui: &mut Ui, bersagli: &[Bersaglio]) {
    let massimo = bersagli.iter().map(|b| b.tempo_ms).fold(0.0, f64::max);
    let (risposta, p, dentro, y) = assi(ui, 150.0, cima(massimo), |v| format!("{v:.0} ms"));
    let passo = dentro.width() / bersagli.len().max(1) as f32;
    let spazio = if passo > 4.0 { 1.0 } else { 0.0 };
    let sopra = risposta
        .hover_pos()
        .filter(|q| dentro.x_range().contains(q.x))
        .map(|q| (((q.x - dentro.left()) / passo) as usize).min(bersagli.len().saturating_sub(1)));
    for (i, b) in bersagli.iter().enumerate() {
        let x = dentro.left() + passo * i as f32;
        let r = Rect::from_min_max(
            Pos2::new(x + spazio, y(b.tempo_ms)),
            Pos2::new(x + passo - spazio, dentro.bottom()),
        );
        let colore = if sopra == Some(i) {
            Color32::WHITE
        } else if b.overshoot > 0 {
            CHIARO
        } else {
            ACCENTO
        };
        p.rect_filled(r, CornerRadius::ZERO, colore);
    }
    if let Some(i) = sopra {
        let b = &bersagli[i];
        let direzione = statistiche::direzione(b).map_or(String::new(), |d| format!(", {}", d.nome()));
        risposta.on_hover_text_at_pointer(format!(
            "Bersaglio {}: {:.0} ms, {} overshoot, a {:.0}°{direzione}",
            i + 1,
            b.tempo_ms,
            b.overshoot,
            b.distanza_gradi
        ));
    }
}

fn dettaglio(ui: &mut Ui, d: &Dettaglio, tracking: bool) {
    let s = &d.sintesi;
    ui.label(RichText::new(format!("Giro del {}", s.data)).size(18.0).strong());
    egui::Grid::new("dettaglio").num_columns(4).spacing([40.0, 8.0]).show(ui, |ui| {
        ui.label("Punteggio");
        ui.label(RichText::new(testo_punteggio(tracking, s.punteggio)).strong());
        ui.label("Precisione");
        ui.label(RichText::new(percentuale(s.precisione)).strong());
        ui.end_row();
        ui.label("Colpi ed errori");
        // Nel tracking non ci sono colpi, errori né overshoot: come nell'elenco, un trattino.
        let senza = |t: String| if tracking { "-".to_string() } else { t };
        ui.label(RichText::new(senza(format!("{} e {}", s.colpi, s.errori))).strong());
        ui.label("Tempo medio");
        ui.label(RichText::new(millisecondi(s.tempo_medio_ms)).strong());
        ui.end_row();
        ui.label("Overshoot");
        ui.label(RichText::new(senza(s.overshoot.to_string())).strong());
        ui.label("Sensibilità");
        ui.label(RichText::new(&s.sensibilita).strong());
        ui.end_row();
        if let Some(p) = &s.parametri {
            ui.label("Parametri");
            ui.label(
                RichText::new(format!("{p} (dimensione / velocità): fuori da record e grafici")).strong(),
            );
            ui.end_row();
        }
    });
    let Some((g, gruppi)) = &d.giro else {
        ui.add_space(6.0);
        ui.label(piccolo(if s.percorso.is_some() {
            "Il file di questo giro non si legge più: restano i numeri qui sopra, senza il tempo di ogni bersaglio."
        } else {
            "Questo giro non è stato salvato nello storico: restano i numeri qui sopra, senza il tempo di ogni bersaglio."
        }));
        if !tracking {
            tabelle_gruppi(ui, "dettaglio", &s.gruppi, None, None);
        }
        return;
    };
    if tracking {
        ui.add_space(6.0);
        ui.label(piccolo("Nel tracking non ci sono bersagli da colpire uno per uno."));
        return;
    }
    titoletto(ui, "Tempo di ogni bersaglio");
    if g.bersagli.is_empty() {
        ui.label(piccolo("Nessun bersaglio colpito in questo giro."));
        return;
    }
    ui.label(piccolo(format!(
        "{} bersagli in ordine; in chiaro quelli con almeno un overshoot (il mirino è entrato nella sfera ed è uscito \
         senza colpirla). Col mouse sopra una barra, i suoi numeri.",
        g.bersagli.len()
    )));
    barre(ui, &g.bersagli);
    tabelle_gruppi(ui, "dettaglio", gruppi, None, None);
}

/// La pagina Statistiche, nel pannello a destra della barra della home. `saltati` sono i file dello storico che non
/// si leggono; `noti` gli scenari caricati, per i nomi e per sapere quali sono di tracking.
pub fn mostra(
    ui: &mut Ui,
    v: &mut Vista,
    s: &Statistiche,
    noti: &[Scenario],
    saltati: u32,
    adesso_ms: i64,
    avvio_ms: i64,
) -> Azione {
    v.aggiorna(s, noti, adesso_ms, avvio_ms);
    let Some(c) = v.calcolo.as_ref() else { return Azione::Nessuna };
    ui.set_max_width(ui.available_width().min(LARGHEZZA));
    let mut aperto = None;
    let mut chiudi = false;
    if let Some(d) = &v.dettaglio {
        ui.label(piccolo(&c.nome));
        egui::ScrollArea::vertical()
            .id_salt("dettaglio giro")
            .max_height((ui.available_height() - SOTTO).max(200.0))
            .auto_shrink([false, false])
            .show(ui, |ui| dettaglio(ui, d, d.sintesi.tracking));
        ui.add_space(6.0);
        chiudi = ui
            .add_sized(
                [240.0, 38.0],
                egui::Button::new(RichText::new("Torna all'elenco").size(16.0).strong()),
            )
            .clicked();
    } else {
        let (mut scenario_scelto, mut periodo, mut scheda) = (v.scenario.clone(), v.periodo, v.scheda);
        // Una riga alta come la tendina, con le scritte centrate in verticale (with_layout prenderebbe tutta l'altezza).
        let riga = vec2(ui.available_width(), ui.spacing().interact_size.y + 6.0);
        ui.allocate_ui_with_layout(riga, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label("Scenario");
            egui::ComboBox::from_id_salt("scenario statistiche")
                .selected_text(&c.nome)
                .width(220.0)
                .height(400.0)
                .show_ui(ui, |ui| {
                    for (id, testo) in &c.scenari {
                        ui.selectable_value(&mut scenario_scelto, id.clone(), testo);
                    }
                });
            ui.add_space(24.0);
            ui.label("Periodo");
            for p in Periodo::TUTTI {
                ui.selectable_value(&mut periodo, p, p.nome());
            }
        });
        if !c.ha_giri {
            ui.add_space(6.0);
            ui.label(format!(
                "Nessun giro salvato di {}. Ogni giro finito compare qui, con il record e l'andamento.",
                c.nome
            ));
        } else {
            ui.horizontal(|ui| {
                for sc in Scheda::TUTTE {
                    ui.selectable_value(&mut scheda, sc, RichText::new(sc.nome()).size(16.0));
                }
            });
            ui.separator();
            let altezza = (ui.available_height() - SOTTO).max(200.0);
            if c.indici.is_empty() {
                ui.label(format!("Nessun giro negli ultimi {}.", v.periodo.nome()));
            } else if v.scheda == Scheda::Giri {
                // L'elenco scorre da sé e costruisce solo le righe visibili: non dentro un'altra area che scorre.
                aperto = elenco(ui, s, &c.indici, c.tracking, altezza);
            } else if c.cambiati == c.indici.len() {
                ui.label(
                    "Nel periodo ci sono solo giri coi parametri cambiati o la sensibilità a caso: record, grafici e \
                     confronti contano i giri coi parametri standard e la sensibilità fissa. Sono nella scheda Giri.",
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("contenuto statistiche", v.scheda as u8))
                    .max_height(altezza)
                    // Altezza fissa: le schede non si spostano passando da una all'altra.
                    .auto_shrink([false, false])
                    .show(ui, |ui| match v.scheda {
                        Scheda::Andamento => andamento(ui, c, c.tracking),
                        Scheda::Giorni => giorni(ui, c, c.tracking),
                        Scheda::PuntiDeboli => deboli(ui, &c.deboli, c.tracking),
                        Scheda::Giri => {}
                    });
            }
        }
        if (scenario_scelto.as_str(), periodo, scheda) != (v.scenario.as_str(), v.periodo, v.scheda) {
            // I conti nuovi al prossimo frame, che egui chiede da sé dopo un clic.
            (v.scenario, v.periodo, v.scheda) = (scenario_scelto, periodo, scheda);
        }
    }
    if saltati > 0 {
        ui.label(piccolo(format!("{saltati} file dello storico non si leggono e sono stati saltati.")));
    }
    if chiudi {
        v.dettaglio = None;
    }
    if let Some(i) = aperto {
        let sintesi = s.giro(i).clone();
        let giro = sintesi.percorso.as_deref().and_then(statistiche::leggi_giro).map(|g| {
            let gruppi = Gruppi::da_bersagli(&g.bersagli);
            (g, gruppi)
        });
        v.dettaglio = Some(Dettaglio { sintesi, giro });
    }
    Azione::Nessuna
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn la_cima_del_grafico_e_tonda_e_sopra_il_massimo() {
        for (m, attesa) in [(44.0, 50.0), (193.0, 250.0), (100.0, 150.0), (0.9, 1.0), (812.0, 900.0)] {
            let c = cima(m);
            assert!(c > m, "{m} -> {c}");
            assert!((c - attesa).abs() < 1e-9, "{m} -> {c} invece di {attesa}");
        }
        assert!(cima(0.0) > 0.0);
    }

    #[test]
    fn una_serie_lunga_si_riduce_con_la_media_di_ogni_tratto() {
        let v: Vec<Option<f64>> = (0..10).map(|i| Some(f64::from(i))).collect();
        assert_eq!(riduci(&v, 20), v, "corta: resta com'è");
        assert_eq!(riduci(&v, 5), [Some(0.5), Some(2.5), Some(4.5), Some(6.5), Some(8.5)]);
        let con_buchi = [None, None, Some(4.0), None];
        assert_eq!(riduci(&con_buchi, 2), [None, Some(4.0)]);
        assert_eq!(riduci(&vec![Some(1.0); 1000], PUNTI_GRAFICO).len(), PUNTI_GRAFICO);
    }
}
