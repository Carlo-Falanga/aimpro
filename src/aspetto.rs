//! I colori dei bersagli (normale, guardato, colpito), i temi della stanza, i colori della stanza scelti a mano e la
//! griglia.
//!
//! Vanno alla scheda video nel buffer delle uniformi, riscritto solo quando cambiano (`grafica.rs`): lo shader
//! sceglie il colore di ogni sfera dal suo stato con `colore_bersaglio` (guardata dall'indice della sfera sotto il
//! mirino, colpita se è quella sotto il mirino mentre nel tracking si spara), quindi regge anche con più sfere.
//! Una sfera colpita in uno scenario a clic sparisce subito: niente dissolvenza.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColoriBersaglio {
    pub normale: [u8; 3],
    pub guardato: [u8; 3],
    pub colpito: [u8; 3],
}

/// Il normale è l'arancione di prima; guardato più chiaro; colpito verde.
impl Default for ColoriBersaglio {
    fn default() -> Self {
        ColoriBersaglio { normale: [255, 176, 33], guardato: [255, 222, 140], colpito: [96, 224, 128] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tema {
    /// La stanza grigia di prima.
    Grafite,
    /// Blu scuro, poca luce.
    Notte,
    /// Chiara, calda.
    Sabbia,
}

/// Le righe sulle superfici della stanza: nessuna, una ogni 4 m, oppure anche una al metro (quella di prima).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Griglia {
    Nessuna,
    Larga,
    #[default]
    Fitta,
}

impl Griglia {
    pub const TUTTE: [Griglia; 3] = [Griglia::Nessuna, Griglia::Larga, Griglia::Fitta];

    pub fn nome(self) -> &'static str {
        match self {
            Griglia::Nessuna => "Nessuna",
            Griglia::Larga => "Larga",
            Griglia::Fitta => "Fitta",
        }
    }

    /// Per lo shader, nella quarta componente del colore delle righe.
    pub fn codice(self) -> f32 {
        match self {
            Griglia::Nessuna => 0.0,
            Griglia::Larga => 1.0,
            Griglia::Fitta => 2.0,
        }
    }
}

/// I colori della stanza scelti a mano (8 bit per canale, in gamma come la superficie).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StanzaPersonale {
    pub pareti: [u8; 3],
    pub pavimento: [u8; 3],
    pub soffitto: [u8; 3],
    pub linee: [u8; 3],
}

impl StanzaPersonale {
    /// Il punto di partenza: i colori di un tema.
    pub fn da(c: &ColoriStanza) -> Self {
        let b = |v: [f32; 3]| v.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
        StanzaPersonale {
            pareti: b(c.pareti),
            pavimento: b(c.pavimento),
            soffitto: b(c.soffitto),
            linee: b(c.linee),
        }
    }

    /// Testo e accento del giro: chiari o scuri, quelli che si staccano di più da soffitto e pareti.
    pub fn colori(&self, griglia: Griglia) -> ColoriStanza {
        let f = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
        let (pareti, soffitto, pavimento) = (f(self.pareti), f(self.soffitto), f(self.pavimento));
        let peggiore = |t: [f32; 4], a: [f32; 4]| {
            [t, a]
                .iter()
                .flat_map(|c| [contrasto(*c, soffitto), contrasto(*c, pareti)])
                .fold(f32::MAX, f32::min)
        };
        let (testo, accento) = if peggiore(CHIARO, ARANCIO) >= peggiore(SCURO, ACCENTO_SCURO) {
            (CHIARO, ARANCIO)
        } else {
            (SCURO, ACCENTO_SCURO)
        };
        ColoriStanza {
            pavimento,
            soffitto,
            pareti,
            linee: f(self.linee),
            fondo: pavimento.map(|v| v * 0.7),
            testo,
            accento,
            griglia,
        }
    }
}

/// Il rapporto di contrasto WCAG fra un colore (mescolato col fondo secondo la sua opacità, in gamma come la
/// superficie) e il fondo.
fn contrasto(colore: [f32; 4], fondo: [f32; 3]) -> f32 {
    fn luminanza(c: [f32; 3]) -> f32 {
        let l = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2])
    }
    let a = colore[3];
    let visto: [f32; 3] = std::array::from_fn(|i| colore[i] * a + fondo[i] * (1.0 - a));
    let (t, f) = (luminanza(visto), luminanza(fondo));
    (t.max(f) + 0.05) / (t.min(f) + 0.05)
}

/// I colori della stanza in gamma (la superficie non è sRGB), da 0 a 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColoriStanza {
    pub pavimento: [f32; 3],
    pub soffitto: [f32; 3],
    pub pareti: [f32; 3],
    pub linee: [f32; 3],
    /// Il fondo dietro i pannelli (si vede solo fuori dalla stanza, all'avvio).
    pub fondo: [f32; 3],
    /// Tempo e punteggio nel giro: chiari sulle stanze scure, scuri su Sabbia.
    pub testo: [f32; 4],
    /// La precisione dal vivo e la barra del tempo: l'arancio di sempre, più scuro su Sabbia.
    pub accento: [f32; 4],
    pub griglia: Griglia,
}

impl Tema {
    pub const TUTTI: [Tema; 3] = [Tema::Grafite, Tema::Notte, Tema::Sabbia];

    pub fn nome(self) -> &'static str {
        match self {
            Tema::Grafite => "Grafite",
            Tema::Notte => "Notte",
            Tema::Sabbia => "Sabbia",
        }
    }

    pub fn colori(self) -> ColoriStanza {
        match self {
            Tema::Grafite => ColoriStanza {
                pavimento: [0.105, 0.11, 0.122],
                soffitto: [0.13, 0.135, 0.15],
                pareti: [0.16, 0.168, 0.185],
                linee: [0.27, 0.285, 0.31],
                fondo: [0.07, 0.07, 0.08],
                testo: CHIARO,
                accento: ARANCIO,
                griglia: Griglia::Fitta,
            },
            Tema::Notte => ColoriStanza {
                pavimento: [0.055, 0.07, 0.105],
                soffitto: [0.04, 0.05, 0.08],
                pareti: [0.07, 0.085, 0.125],
                linee: [0.16, 0.22, 0.33],
                fondo: [0.03, 0.035, 0.05],
                testo: CHIARO,
                accento: ARANCIO,
                griglia: Griglia::Fitta,
            },
            Tema::Sabbia => ColoriStanza {
                pavimento: [0.6, 0.56, 0.5],
                soffitto: [0.7, 0.67, 0.62],
                pareti: [0.74, 0.71, 0.66],
                linee: [0.5, 0.46, 0.4],
                fondo: [0.62, 0.6, 0.56],
                testo: SCURO,
                accento: ACCENTO_SCURO,
                griglia: Griglia::Fitta,
            },
        }
    }
}

/// Il testo del giro sulle stanze scure (quello di prima).
const CHIARO: [f32; 4] = [0.92, 0.92, 0.92, 0.9];
/// L'arancio della precisione e della barra sulle stanze scure (quello di prima).
const ARANCIO: [f32; 4] = [1.0, 0.69, 0.13, 0.95];
/// Testo e accento sulle stanze chiare (quelli di Sabbia).
const SCURO: [f32; 4] = [0.12, 0.11, 0.1, 0.92];
const ACCENTO_SCURO: [f32; 4] = [0.34, 0.17, 0.0, 0.95];

/// Un colore di 8 bit per canale in un vec4 per lo shader (in gamma, come la superficie).
pub fn vec4(c: [u8; 3]) -> [f32; 4] {
    [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0]
}

pub fn vec4_f(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 1.0]
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn il_normale_e_l_arancione_di_prima() {
        // Lo shader aveva (1.0, 0.69, 0.13): 255, 176, 33 in 8 bit.
        let c = vec4(ColoriBersaglio::default().normale);
        assert!((c[0] - 1.0).abs() < 0.005 && (c[1] - 0.69).abs() < 0.005 && (c[2] - 0.13).abs() < 0.005);
    }

    #[test]
    fn grafite_e_la_stanza_di_prima() {
        let g = Tema::Grafite.colori();
        assert_eq!(g.pareti, [0.16, 0.168, 0.185]);
        assert_eq!(g.linee, [0.27, 0.285, 0.31]);
        assert_eq!(g.fondo, [0.07, 0.07, 0.08]);
    }

    /// Tempo, punteggio e precisione stanno sul soffitto e sulle pareti: in ogni tema devono staccare almeno 4,5 a 1
    /// (la soglia WCAG del testo).
    #[test]
    fn il_tempo_si_legge_in_ogni_tema() {
        for t in Tema::TUTTI {
            let c = t.colori();
            for colore in [c.testo, c.accento] {
                for fondo in [c.soffitto, c.pareti] {
                    let rapporto = contrasto(colore, fondo);
                    assert!(rapporto >= 4.5, "{}: {rapporto}", t.nome());
                }
            }
        }
    }

    /// Con i colori scelti a mano il testo del giro diventa scuro su una stanza chiara e chiaro su una scura.
    #[test]
    fn il_testo_segue_la_stanza_personale() {
        let chiara = StanzaPersonale {
            pareti: [200, 200, 200],
            pavimento: [120, 120, 120],
            soffitto: [210, 210, 210],
            linee: [150, 150, 150],
        };
        let c = chiara.colori(Griglia::Nessuna);
        assert_eq!(c.testo, SCURO);
        assert_eq!(c.griglia, Griglia::Nessuna);
        let scura = StanzaPersonale { pareti: [20, 20, 30], soffitto: [10, 10, 20], ..chiara };
        assert_eq!(scura.colori(Griglia::Fitta).testo, CHIARO);
        // Partire da un tema e tornare ai colori dà gli stessi colori, a meno dell'arrotondamento a 8 bit.
        let g = Tema::Grafite.colori();
        let p = StanzaPersonale::da(&g).colori(Griglia::Fitta);
        assert!((0..3).all(|i| (p.pareti[i] - g.pareti[i]).abs() < 0.003), "{:?}", p.pareti);
        assert_eq!(p.testo, g.testo);
    }

    #[test]
    fn tre_temi_diversi() {
        let c: Vec<ColoriStanza> = Tema::TUTTI.iter().map(|t| t.colori()).collect();
        assert_eq!(c.len(), 3);
        assert!(c[0] != c[1] && c[1] != c[2] && c[0] != c[2]);
        // In ogni tema le linee si staccano dalle pareti.
        for t in &c {
            let d: f32 = (0..3).map(|i| (t.linee[i] - t.pareti[i]).abs()).sum();
            assert!(d > 0.15, "{d}");
        }
    }
}
