//! Il formato degli scenari a bersagli in metri (`motore = "kovaaks"`), quelli convertiti dai file .sce di KovaaK's:
//! corpi che corrono e saltano, un'arma con cadenza e caricatore, il punteggio come in KovaaK's. Tutto in metri e
//! secondi. Il formato è descritto nel `CLAUDE.md` del repo.

use glam::DVec3;
use serde::Deserialize;

use crate::bersagli::{Forma, Moto, Sagoma, Schivata};

/// Profili di corpo diversi in uno scenario.
pub const MAX_PROFILI: usize = 8;
/// Corpi in campo insieme.
pub const MAX_CORPI: usize = 16;
/// Punti di comparsa tenuti come lista (oltre, il convertitore tiene il rettangolo che li contiene).
pub const MAX_PUNTI: usize = 16;

/// Un tipo di bersaglio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profilo {
    pub sagoma: Sagoma,
    pub moto: Moto,
    pub schivata: Schivata,
    /// Punti vita (il danno dell'arma li toglie).
    pub vita: f64,
    /// Vita che torna al secondo.
    pub rigenerazione: f64,
    /// Dopo l'abbattimento ricompare dopo un'attesa a caso fra questi due, in secondi.
    pub ricomparsa_min: f64,
    pub ricomparsa_max: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arma {
    pub danno: f64,
    /// Secondi fra due colpi (la cadenza).
    pub intervallo: f64,
    /// Tenendo premuto spara di continuo; altrimenti un colpo (o `colpi_per_clic`) per clic.
    pub automatica: bool,
    pub colpi_per_clic: u32,
    /// Colpi nel caricatore (0 = infinito) e quanto si aspetta a ricaricare da vuoto.
    pub caricatore: u32,
    pub ricarica: f64,
    /// Metri di cui il colpo allarga ogni bersaglio (`HitscanRadius`).
    pub margine: f64,
}

/// Il punteggio come in KovaaK's: per uccisione, per danno e per secondo sul bersaglio, per la precisione se chiesto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Punti {
    pub per_uccisione: f64,
    pub per_danno: f64,
    pub per_secondo: f64,
    /// Per ogni colpo a segno (`ScorePerHit`) e, tolti, per ogni colpo a vuoto (`ScoreLossPerMiss`).
    pub per_colpo: f64,
    pub per_errore: f64,
    pub per_precisione: bool,
}

// Tutto `Copy` e senza Box: le regole si copiano nel giro senza allocare.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Comparsa {
    /// Uniforme nel parallelepipedo fra i due angoli (i piedi del corpo).
    Rettangolo { min: DVec3, max: DVec3 },
    /// Uno dei punti a caso.
    Punti { n: usize, p: [DVec3; MAX_PUNTI] },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kovaaks {
    pub profili: [Profilo; MAX_PROFILI],
    pub n_profili: usize,
    /// Il profilo di ogni corpo in campo.
    pub corpi: [u8; MAX_CORPI],
    pub n_corpi: usize,
    /// I profili in sequenza, uno dopo l'altro (le rotazioni .rot e i "gauntlet"), invece di tutti insieme.
    pub rotazione: bool,
    /// Nella rotazione: quanti bersagli in campo insieme (la .rot ripetuta in `AddedBots`), e se il profilo di
    /// ognuno si sceglie a caso (`Randomized`) invece che in ordine.
    pub in_campo: usize,
    pub a_caso: bool,
    /// Quante volte ricompaiono in tutto (0 = sempre): finite le vite, il giro finisce.
    pub vite: u32,
    /// I bersagli non muoiono: conta il danno o il tempo sul bersaglio (tracking).
    pub invincibili: bool,
    pub comparsa: Comparsa,
    pub arma: Arma,
    pub punti: Punti,
    /// Il tempo dei bersagli rispetto a quello del giro (`Timescale`).
    pub tempo: f64,
}

impl Kovaaks {
    /// Il tracking: si tiene premuto su un bersaglio che non muore e conta il tempo o il danno.
    pub fn tracking(&self) -> bool {
        self.invincibili || self.punti.per_secondo > 0.0
    }
}

// ------------------------------------------------------------------ il file

impl Default for FileGiro {
    fn default() -> Self {
        FileGiro { rotazione: false, vite: 0, invincibili: false, tempo: None, in_campo: 1, a_caso: false }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub arma: FileArma,
    pub punti: FilePunti,
    #[serde(default)]
    pub giro: FileGiro,
    pub comparsa: FileComparsa,
    #[serde(rename = "profilo")]
    pub profili: Vec<FileProfilo>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileArma {
    pub danno: f64,
    pub intervallo_s: f64,
    #[serde(default)]
    pub automatica: bool,
    #[serde(default = "uno")]
    pub colpi_per_clic: u32,
    #[serde(default)]
    pub caricatore: u32,
    #[serde(default)]
    pub ricarica_s: f64,
    #[serde(default)]
    pub margine: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilePunti {
    #[serde(default)]
    pub per_uccisione: f64,
    #[serde(default)]
    pub per_danno: f64,
    #[serde(default)]
    pub per_secondo: f64,
    #[serde(default)]
    pub per_colpo: f64,
    #[serde(default)]
    pub per_errore: f64,
    #[serde(default)]
    pub per_precisione: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileGiro {
    #[serde(default)]
    pub rotazione: bool,
    #[serde(default)]
    pub vite: u32,
    #[serde(default)]
    pub invincibili: bool,
    #[serde(default)]
    pub tempo: Option<f64>,
    /// Nella rotazione: bersagli in campo insieme (1 se manca) e profili a caso.
    #[serde(default = "uno")]
    pub in_campo: u32,
    #[serde(default)]
    pub a_caso: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileComparsa {
    #[serde(default)]
    pub min: Option<[f64; 3]>,
    #[serde(default)]
    pub max: Option<[f64; 3]>,
    #[serde(default)]
    pub punti: Vec<[f64; 3]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileProfilo {
    #[serde(default = "uno")]
    pub numero: u32,
    pub forma: Forma,
    pub altezza: f64,
    pub raggio: f64,
    #[serde(default)]
    pub testa: f64,
    #[serde(default)]
    pub testa_su: f64,
    pub vita: f64,
    #[serde(default)]
    pub rigenerazione: f64,
    #[serde(default)]
    pub ricomparsa_min_s: f64,
    #[serde(default)]
    pub ricomparsa_max_s: f64,
    #[serde(default)]
    pub velocita: f64,
    #[serde(default)]
    pub accelerazione: f64,
    #[serde(default = "uno_f")]
    pub controllo_in_aria: f64,
    #[serde(default)]
    pub gravita: f64,
    #[serde(default)]
    pub salto: f64,
    #[serde(default)]
    pub rimbalzo: bool,
    #[serde(default = "uno_f")]
    pub mult_lato: f64,
    #[serde(default)]
    pub lato: bool,
    #[serde(default)]
    pub avanti: bool,
    #[serde(default = "uno_f")]
    pub lato_min_s: f64,
    #[serde(default = "uno_f")]
    pub lato_max_s: f64,
    #[serde(default = "uno_f")]
    pub mult_sinistra: f64,
    #[serde(default = "uno_f")]
    pub mult_destra: f64,
    #[serde(default = "uno_f")]
    pub avanti_min_s: f64,
    #[serde(default = "uno_f")]
    pub avanti_max_s: f64,
    #[serde(default)]
    pub pausa_min_s: f64,
    #[serde(default)]
    pub pausa_max_s: f64,
    #[serde(default)]
    pub salto_prob: f64,
    #[serde(default = "uno_f")]
    pub salto_min_s: f64,
    #[serde(default = "uno_f")]
    pub salto_max_s: f64,
    #[serde(default)]
    pub distanza_min: f64,
    #[serde(default = "mille")]
    pub distanza_max: f64,
}

fn uno() -> u32 {
    1
}
fn uno_f() -> f64 {
    1.0
}
fn mille() -> f64 {
    1000.0
}

fn fra(nome: &str, v: f64, lo: f64, hi: f64) -> Result<(), String> {
    if v.is_finite() && (lo..=hi).contains(&v) {
        Ok(())
    } else {
        Err(format!("{nome} = {v} fuori dai limiti ({lo} - {hi})"))
    }
}

impl File {
    /// Controlla i valori e li porta nelle strutture del giro.
    pub fn valida(&self) -> Result<Kovaaks, String> {
        let a = &self.arma;
        fra("arma.danno", a.danno, 0.0, 100_000.0)?;
        fra("arma.intervallo_s", a.intervallo_s, 0.005, 10.0)?;
        fra("arma.ricarica_s", a.ricarica_s, 0.0, 10.0)?;
        fra("arma.margine", a.margine, 0.0, 2.0)?;
        if !(1..=20).contains(&a.colpi_per_clic) || a.caricatore > 10_000 {
            return Err("arma.colpi_per_clic (1 - 20) o arma.caricatore (0 - 10000) fuori dai limiti".into());
        }
        let p = &self.punti;
        for (n, v) in [
            ("per_uccisione", p.per_uccisione),
            ("per_danno", p.per_danno),
            ("per_secondo", p.per_secondo),
            ("per_colpo", p.per_colpo),
            ("per_errore", p.per_errore),
        ] {
            fra(&format!("punti.{n}"), v, 0.0, 100_000.0)?;
        }
        let tempo = self.giro.tempo.unwrap_or(1.0);
        fra("giro.tempo", tempo, 0.1, 4.0)?;
        if self.profili.is_empty() || self.profili.len() > MAX_PROFILI {
            return Err(format!("da 1 a {MAX_PROFILI} [[profilo]]"));
        }
        let mut profili = [PROFILO_VUOTO; MAX_PROFILI];
        let mut corpi = [0u8; MAX_CORPI];
        let mut n_corpi = 0;
        for (i, f) in self.profili.iter().enumerate() {
            let q = |c: &str| format!("profilo {}: {c}", i + 1);
            fra(&q("altezza"), f.altezza, 0.05, 20.0)?;
            fra(&q("raggio"), f.raggio, 0.02, 10.0)?;
            fra(&q("testa"), f.testa, 0.0, 5.0)?;
            fra(&q("testa_su"), f.testa_su, -20.0, 40.0)?;
            fra(&q("vita"), f.vita, 0.001, 1_000_000.0)?;
            fra(&q("rigenerazione"), f.rigenerazione, 0.0, 1_000_000.0)?;
            fra(&q("ricomparsa_min_s"), f.ricomparsa_min_s, 0.0, 30.0)?;
            fra(&q("ricomparsa_max_s"), f.ricomparsa_max_s, f.ricomparsa_min_s, 30.0)?;
            fra(&q("velocita"), f.velocita, 0.0, 100.0)?;
            fra(&q("accelerazione"), f.accelerazione, 0.0, 10_000.0)?;
            fra(&q("controllo_in_aria"), f.controllo_in_aria, 0.0, 1.0)?;
            fra(&q("gravita"), f.gravita, 0.0, 200.0)?;
            fra(&q("salto"), f.salto, 0.0, 100.0)?;
            fra(&q("mult_lato"), f.mult_lato, 0.0, 4.0)?;
            fra(&q("lato_min_s"), f.lato_min_s, 0.01, 60.0)?;
            fra(&q("lato_max_s"), f.lato_max_s, f.lato_min_s, 60.0)?;
            fra(&q("mult_sinistra"), f.mult_sinistra, 0.1, 10.0)?;
            fra(&q("mult_destra"), f.mult_destra, 0.1, 10.0)?;
            fra(&q("avanti_min_s"), f.avanti_min_s, 0.01, 60.0)?;
            fra(&q("avanti_max_s"), f.avanti_max_s, f.avanti_min_s, 60.0)?;
            fra(&q("pausa_min_s"), f.pausa_min_s, 0.0, 10.0)?;
            fra(&q("pausa_max_s"), f.pausa_max_s, f.pausa_min_s, 10.0)?;
            fra(&q("salto_prob"), f.salto_prob, 0.0, 1.0)?;
            fra(&q("salto_min_s"), f.salto_min_s, 0.01, 60.0)?;
            fra(&q("salto_max_s"), f.salto_max_s, f.salto_min_s, 60.0)?;
            fra(&q("distanza_min"), f.distanza_min, 0.0, 1000.0)?;
            fra(&q("distanza_max"), f.distanza_max, f.distanza_min, 1000.0)?;
            if f.numero as usize + n_corpi > MAX_CORPI {
                return Err(format!("al massimo {MAX_CORPI} bersagli in tutto"));
            }
            for _ in 0..f.numero {
                corpi[n_corpi] = i as u8;
                n_corpi += 1;
            }
            profili[i] = Profilo {
                sagoma: Sagoma {
                    forma: f.forma,
                    altezza: f.altezza,
                    raggio: f.raggio,
                    testa: f.testa,
                    testa_su: f.testa_su,
                },
                moto: Moto {
                    velocita: f.velocita,
                    accelerazione: f.accelerazione,
                    controllo_in_aria: f.controllo_in_aria,
                    gravita: f.gravita,
                    salto: f.salto,
                    rimbalzo: f.rimbalzo,
                    mult_lato: f.mult_lato,
                },
                schivata: Schivata {
                    lato: f.lato && f.velocita > 0.0,
                    avanti: f.avanti && f.velocita > 0.0,
                    lato_min: f.lato_min_s,
                    lato_max: f.lato_max_s,
                    mult_sinistra: f.mult_sinistra,
                    mult_destra: f.mult_destra,
                    avanti_min: f.avanti_min_s,
                    avanti_max: f.avanti_max_s,
                    pausa_min: f.pausa_min_s,
                    pausa_max: f.pausa_max_s,
                    salto_prob: f.salto_prob,
                    salto_min: f.salto_min_s,
                    salto_max: f.salto_max_s,
                    distanza_min: f.distanza_min,
                    distanza_max: f.distanza_max,
                },
                vita: f.vita,
                rigenerazione: f.rigenerazione,
                ricomparsa_min: f.ricomparsa_min_s,
                ricomparsa_max: f.ricomparsa_max_s,
            };
        }
        if n_corpi == 0 {
            return Err("nessun bersaglio (numero = 0 in tutti i profili)".into());
        }
        if !(1..=MAX_CORPI as u32).contains(&self.giro.in_campo) {
            return Err(format!("giro.in_campo fra 1 e {MAX_CORPI}"));
        }
        let c = &self.comparsa;
        let comparsa = match (c.min, c.max, c.punti.len()) {
            (Some(lo), Some(hi), 0) => {
                let (lo, hi) = (DVec3::from(lo), DVec3::from(hi));
                if !(lo.cmple(hi).all() && lo.is_finite() && hi.is_finite()) {
                    return Err("comparsa.min deve stare sotto comparsa.max su ogni asse".into());
                }
                Comparsa::Rettangolo { min: lo, max: hi }
            }
            (None, None, n) if (1..=MAX_PUNTI).contains(&n) => {
                let mut p = [DVec3::ZERO; MAX_PUNTI];
                for (i, q) in c.punti.iter().enumerate() {
                    p[i] = DVec3::from(*q);
                    if !p[i].is_finite() {
                        return Err("comparsa.punti con un valore non valido".into());
                    }
                }
                Comparsa::Punti { n, p }
            }
            _ => return Err(format!("comparsa: min e max, oppure da 1 a {MAX_PUNTI} punti")),
        };
        Ok(Kovaaks {
            profili,
            n_profili: self.profili.len(),
            corpi,
            n_corpi,
            rotazione: self.giro.rotazione,
            in_campo: self.giro.in_campo as usize,
            a_caso: self.giro.a_caso,
            vite: self.giro.vite,
            invincibili: self.giro.invincibili,
            comparsa,
            arma: Arma {
                danno: a.danno,
                intervallo: a.intervallo_s,
                automatica: a.automatica,
                colpi_per_clic: a.colpi_per_clic,
                caricatore: a.caricatore,
                ricarica: a.ricarica_s,
                margine: a.margine,
            },
            punti: Punti {
                per_uccisione: p.per_uccisione,
                per_danno: p.per_danno,
                per_secondo: p.per_secondo,
                per_colpo: p.per_colpo,
                per_errore: p.per_errore,
                per_precisione: p.per_precisione,
            },
            tempo,
        })
    }
}

const PROFILO_VUOTO: Profilo = Profilo {
    sagoma: Sagoma { forma: Forma::Cilindro, altezza: 1.0, raggio: 0.3, testa: 0.0, testa_su: 0.0 },
    moto: Moto {
        velocita: 0.0,
        accelerazione: 0.0,
        controllo_in_aria: 1.0,
        gravita: 0.0,
        salto: 0.0,
        rimbalzo: false,
        mult_lato: 1.0,
    },
    schivata: Schivata {
        lato: false,
        avanti: false,
        lato_min: 1.0,
        lato_max: 1.0,
        mult_sinistra: 1.0,
        mult_destra: 1.0,
        avanti_min: 1.0,
        avanti_max: 1.0,
        pausa_min: 0.0,
        pausa_max: 0.0,
        salto_prob: 0.0,
        salto_min: 1.0,
        salto_max: 1.0,
        distanza_min: 0.0,
        distanza_max: 1000.0,
    },
    vita: 1.0,
    rigenerazione: 0.0,
    ricomparsa_min: 0.0,
    ricomparsa_max: 0.0,
};
