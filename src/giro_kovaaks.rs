//! Il giro degli scenari a bersagli in metri (`motore = "kovaaks"`): i corpi in campo, l'arma con cadenza e
//! caricatore, il punteggio come in KovaaK's. `Giro` lo usa al posto delle sfere quando le regole hanno `kovaaks`.
//!
//! I tempi qui sono in secondi del giro (il tempo di gioco); i corpi si muovono nel tempo dei bersagli, che è quello
//! del giro per `Kovaaks::tempo` (il `Timescale` di KovaaK's). Tutto `Copy`, nessuna allocazione.

use glam::DVec3;

use crate::bersagli::{Corpo, Recinto};
use crate::giro::Caso;
use crate::kovaaks::{Comparsa, Kovaaks, MAX_CORPI};
use crate::scenari::Stanza;

#[derive(Clone, Copy, Debug, Default)]
pub struct Bersaglio {
    pub corpo: Corpo,
    pub profilo: usize,
    /// Vita all'istante `ultimo_danno` (poi si rigenera).
    vita: f64,
    ultimo_danno: f64,
    /// Quando compare, in secondi del giro (dopo un abbattimento passa l'attesa di ricomparsa).
    pub comparsa: f64,
    /// In campo: le rotazioni ne tengono in campo uno alla volta, e finite le vite non torna più.
    pub attivo: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct StatoKovaaks {
    pub k: Kovaaks,
    pub bersagli: [Bersaglio; MAX_CORPI],
    occhio: DVec3,
    recinti: [Recinto; crate::kovaaks::MAX_PROFILI],
    /// Il prossimo profilo della rotazione.
    turno: usize,
    /// Comparse fatte (contano le vite).
    nati: u32,
    pub uccisioni: u32,
    pub danno: f64,
    /// Secondi col mirino su un bersaglio e il tasto giù.
    pub sul_bersaglio: f64,
    pub spari: u32,
    pub a_segno: u32,
    /// Colpi rimasti nel caricatore e fine della ricarica (secondi del giro).
    pub caricatore: u32,
    pub fine_ricarica: f64,
    /// Cresce a ogni cambio che lo shader deve sapere (tratto, comparsa, abbattimento).
    pub versione: u64,
    /// Il piede del bersaglio dell'ultimo colpo, all'istante del colpo.
    pub colpito: DVec3,
    /// Il secondo del giro dell'ultima uccisione (per il tempo fra un bersaglio abbattuto e l'altro).
    pub ultima_uccisione: f64,
}

impl StatoKovaaks {
    pub fn new(k: Kovaaks, stanza: Stanza, occhio: DVec3) -> StatoKovaaks {
        let mut recinti = [Recinto { x: (0.0, 0.0), z: (0.0, 0.0) }; crate::kovaaks::MAX_PROFILI];
        for (i, r) in recinti.iter_mut().enumerate().take(k.n_profili) {
            let raggio = k.profili[i].sagoma.raggio;
            let mezza = (stanza.larghezza / 2.0 - raggio).max(0.0);
            *r = Recinto {
                x: (stanza.lato - mezza, stanza.lato + mezza),
                z: (-stanza.profondita + raggio, (stanza.dietro - raggio).max(-stanza.profondita + raggio)),
            };
        }
        StatoKovaaks {
            k,
            bersagli: [Bersaglio::default(); MAX_CORPI],
            occhio,
            recinti,
            turno: 0,
            nati: 0,
            uccisioni: 0,
            danno: 0.0,
            sul_bersaglio: 0.0,
            spari: 0,
            a_segno: 0,
            caricatore: k.arma.caricatore,
            fine_ricarica: 0.0,
            versione: 0,
            colpito: occhio,
            ultima_uccisione: 0.0,
        }
    }

    /// Quanti bersagli ci sono (attivi o in attesa).
    pub fn n(&self) -> usize {
        if self.k.rotazione { self.k.in_campo } else { self.k.n_corpi }
    }

    /// Il tempo dei bersagli al secondo `t` del giro.
    pub fn tempo(&self, t: f64) -> f64 {
        t * self.k.tempo
    }

    /// Il giro comincia: i bersagli nascono, al secondo 0.
    pub fn inizia(&mut self, caso: &mut Caso) {
        // Da capo, con le stesse regole e lo stesso recinto.
        *self = StatoKovaaks {
            recinti: self.recinti,
            ..StatoKovaaks::new(self.k, Stanza::STANDARD, self.occhio)
        };
        for i in 0..self.n() {
            self.nasce(i, 0.0, caso);
        }
    }

    fn nasce(&mut self, i: usize, t: f64, caso: &mut Caso) {
        if self.k.vite > 0 && self.nati >= self.k.vite {
            self.bersagli[i].attivo = false;
            self.versione += 1;
            return;
        }
        self.nati += 1;
        let profilo = if self.k.rotazione && self.k.a_caso {
            ((caso.prossimo() * self.k.n_profili as f64) as usize).min(self.k.n_profili - 1)
        } else if self.k.rotazione {
            let p = self.turno % self.k.n_profili;
            self.turno += 1;
            p
        } else {
            self.k.corpi[i] as usize
        };
        let pr = self.k.profili[profilo];
        let piedi = match self.k.comparsa {
            Comparsa::Rettangolo { min, max } => DVec3::new(
                min.x + (max.x - min.x) * caso.prossimo(),
                min.y + (max.y - min.y) * caso.prossimo(),
                min.z + (max.z - min.z) * caso.prossimo(),
            ),
            Comparsa::Punti { n, p } => p[((caso.prossimo() * n as f64) as usize).min(n - 1)],
        };
        // Dentro il recinto del suo profilo (la stanza meno il raggio): da fuori le pareti non lo fermerebbero.
        let r = &self.recinti[profilo];
        let piedi = DVec3::new(piedi.x.clamp(r.x.0, r.x.1), piedi.y, piedi.z.clamp(r.z.0, r.z.1));
        let tb = self.tempo(t);
        self.bersagli[i] = Bersaglio {
            corpo: Corpo::nasce(piedi, tb, &pr.moto, &pr.schivata, self.occhio, caso),
            profilo,
            vita: pr.vita,
            ultimo_danno: t,
            comparsa: t,
            attivo: true,
        };
        self.versione += 1;
    }

    /// Porta i bersagli al secondo `t` del giro; dice se lo shader deve rileggerli.
    pub fn avanza(&mut self, t: f64, caso: &mut Caso) -> bool {
        let tb = self.tempo(t);
        let prima = self.versione;
        for i in 0..self.n() {
            let b = &mut self.bersagli[i];
            if !b.attivo || t < b.comparsa {
                continue;
            }
            let pr = &self.k.profili[b.profilo];
            if b.corpo.avanza(tb, &pr.moto, &pr.schivata, &self.recinti[b.profilo], self.occhio, caso) {
                self.versione += 1;
            }
        }
        self.versione != prima
    }

    /// Il bersaglio si vede al secondo `t`?
    pub fn visibile(&self, i: usize, t: f64) -> bool {
        let b = &self.bersagli[i];
        b.attivo && t >= b.comparsa
    }

    /// Finite le vite e nessuno in campo: il giro finisce.
    pub fn finiti(&self) -> bool {
        self.k.vite > 0 && (0..self.n()).all(|i| !self.bersagli[i].attivo)
    }

    /// Il bersaglio colpito dal raggio dall'occhio in direzione `d` al secondo `t`, il più vicino.
    pub fn guarda(&self, d: DVec3, t: f64) -> Option<usize> {
        let tb = self.tempo(t);
        let margine = self.k.arma.margine;
        let mut scelto = None;
        let mut vicino = f64::INFINITY;
        for i in 0..self.n() {
            if !self.visibile(i, t) {
                continue;
            }
            let b = &self.bersagli[i];
            let s = self.k.profili[b.profilo].sagoma;
            if let Some(c) = s.colpo(b.corpo.posizione(tb), self.occhio, d, margine)
                && c.t < vicino
            {
                vicino = c.t;
                scelto = Some(i);
            }
        }
        scelto
    }

    /// Si può sparare al secondo `t`? Col caricatore vuoto si ricarica e intanto no.
    fn pronta(&mut self, t: f64) -> bool {
        if self.k.arma.caricatore == 0 {
            return true;
        }
        if self.caricatore == 0 {
            if t < self.fine_ricarica {
                return false;
            }
            self.caricatore = self.k.arma.caricatore;
        }
        true
    }

    /// Un colpo al secondo `t` guardando `d`: dice se è andato a segno.
    #[cfg(test)]
    pub fn colpo(&mut self, t: f64, d: DVec3, caso: &mut Caso) -> Option<bool> {
        self.colpi(t, d, caso, 1)
    }

    /// Uno sparo di `pallini` colpi insieme (il fucile a pompa): un solo colpo del caricatore; a segno se almeno
    /// un pallino lo è. `None` se l'arma sta ricaricando.
    pub fn colpi(&mut self, t: f64, d: DVec3, caso: &mut Caso, pallini: u32) -> Option<bool> {
        if !self.pronta(t) {
            return None;
        }
        if self.k.arma.caricatore > 0 {
            self.caricatore -= 1;
            if self.caricatore == 0 {
                self.fine_ricarica = t + self.k.arma.ricarica;
            }
        }
        // Dopo un'uccisione i pallini che restano andrebbero sul corpo già abbattuto: non contano, né a segno né
        // come errori (se no ogni uccisione col fucile porterebbe errori anche con la mira perfetta).
        let prima = self.uccisioni;
        let mut a_segno = false;
        for _ in 0..pallini.max(1) {
            if self.uccisioni > prima {
                break;
            }
            a_segno |= self.pallino(t, d, caso);
        }
        Some(a_segno)
    }

    /// Un pallino: il danno al bersaglio guardato, se c'è.
    fn pallino(&mut self, t: f64, d: DVec3, caso: &mut Caso) -> bool {
        self.spari += 1;
        let Some(i) = self.guarda(d, t) else {
            return false;
        };
        self.a_segno += 1;
        let danno = self.k.arma.danno;
        let pr = self.k.profili[self.bersagli[i].profilo];
        let b = &mut self.bersagli[i];
        if self.k.invincibili {
            self.danno += danno;
            return true;
        }
        let vita = (b.vita + pr.rigenerazione * (t - b.ultimo_danno)).min(pr.vita);
        self.danno += danno.min(vita);
        b.vita = vita - danno;
        b.ultimo_danno = t;
        if b.vita <= 1e-9 {
            let scala = self.k.tempo;
            self.uccisioni += 1;
            // Il centro del corpo, non i piedi: è lì che si mira.
            self.colpito = b.corpo.posizione(t * scala) + DVec3::Y * pr.sagoma.altezza / 2.0;
            self.ultima_uccisione = t;
            let attesa = pr.ricomparsa_min + (pr.ricomparsa_max - pr.ricomparsa_min) * caso.prossimo();
            self.nasce(i, t, caso);
            // Il nuovo compare dopo l'attesa, da fermo (il suo moto parte da lì).
            let occhio = self.occhio;
            let b = &mut self.bersagli[i];
            if attesa > 0.0 && b.attivo {
                b.comparsa = t + attesa;
                let pr = self.k.profili[b.profilo];
                let piedi = b.corpo.posizione(t * scala);
                b.corpo = Corpo::nasce(piedi, b.comparsa * scala, &pr.moto, &pr.schivata, occhio, caso);
            }
        }
        true
    }

    /// Il punteggio come in KovaaK's fino a qui, con `durata` secondi giocati (per il tempo sul bersaglio).
    pub fn punteggio(&self) -> f64 {
        let p = self.k.punti;
        let base = p.per_uccisione * f64::from(self.uccisioni)
            + p.per_danno * self.danno
            + p.per_secondo * self.sul_bersaglio
            + p.per_colpo * f64::from(self.a_segno)
            - p.per_errore * f64::from(self.spari - self.a_segno);
        if p.per_precisione { base * self.precisione().unwrap_or(0.0) } else { base }
    }

    /// Colpi a segno sui colpi sparati.
    pub fn precisione(&self) -> Option<f64> {
        (self.spari > 0).then(|| f64::from(self.a_segno) / f64::from(self.spari))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::scenari::leggi;

    fn stato(testo: &str) -> (StatoKovaaks, Caso) {
        let s = leggi(testo).unwrap();
        let k = s.regole.kovaaks.unwrap();
        let occhio = s.regole.stanza.occhio_mondo();
        let mut st = StatoKovaaks::new(k, s.regole.stanza, occhio);
        let mut caso = Caso::new(5);
        st.inizia(&mut caso);
        (st, caso)
    }

    /// La direzione dall'occhio al centro del corpo `i` al secondo `t`.
    fn mira(st: &StatoKovaaks, i: usize, t: f64) -> DVec3 {
        let b = &st.bersagli[i];
        let s = st.k.profili[b.profilo].sagoma;
        (b.corpo.posizione(st.tempo(t)) + DVec3::Y * (s.altezza / 2.0) - st.occhio).normalize()
    }

    const SMOOTHBOT: &str = include_str!("../scenari/prove/kovaaks-smoothbot.toml");

    /// Il file di prova con i fine riga di questo checkout (`\n` o `\r\n`), così le sostituzioni valgono.
    fn prova(da: &str, a: &str) -> String {
        let testo = SMOOTHBOT.replace("\r\n", "\n");
        assert!(testo.contains(da), "{da}");
        testo.replace(da, a)
    }

    #[test]
    fn i_pallini_dopo_l_uccisione_non_sono_errori() {
        let testo = prova("[giro]\ninvincibili = true", "[giro]")
            .replace("vita = 300.0", "vita = 30.0")
            .replace("automatica = true", "automatica = false");
        let (mut st, mut caso) = stato(&testo);
        let d = mira(&st, 0, 0.0);
        // 9 di danno a pallino: il quarto abbatte, gli altri quattro non contano.
        assert_eq!(st.colpi(0.0, d, &mut caso, 8), Some(true));
        assert_eq!((st.uccisioni, st.spari, st.a_segno), (1, 4, 4));
    }

    #[test]
    fn colpi_a_segno_e_a_vuoto_fanno_e_tolgono_punti() {
        let testo = prova("per_danno = 1.0", "per_colpo = 2.0\nper_errore = 1.5");
        let (mut st, mut caso) = stato(&testo);
        let d = mira(&st, 0, 0.0);
        st.colpo(0.0, d, &mut caso);
        st.colpo(0.1, d, &mut caso);
        st.colpo(0.2, -d, &mut caso);
        assert_eq!((st.spari, st.a_segno), (3, 2));
        assert!((st.punteggio() - (2.0 * 2.0 - 1.5)).abs() < 1e-9, "{}", st.punteggio());
    }

    #[test]
    fn la_rotazione_tiene_in_campo_quanti_bersagli_dice() {
        let (st, _) = stato(&prova("[giro]\ninvincibili = true", "[giro]\nrotazione = true\nin_campo = 3"));
        assert_eq!(st.n(), 3);
        assert!((0..3).all(|i| st.bersagli[i].attivo));
    }

    #[test]
    fn i_pallini_di_uno_sparo_usano_un_colpo_del_caricatore() {
        let (mut st, mut caso) = stato(&prova("automatica = true", "automatica = false\ncaricatore = 8"));
        let d = mira(&st, 0, 0.0);
        assert_eq!(st.colpi(0.0, d, &mut caso, 8), Some(true));
        assert_eq!((st.spari, st.a_segno, st.caricatore), (8, 8, 7));
    }

    #[test]
    fn nel_tracking_il_danno_fa_i_punti_e_il_bersaglio_non_muore() {
        let (mut st, mut caso) = stato(SMOOTHBOT);
        let mut t = 0.0;
        for _ in 0..100 {
            t += 0.046;
            st.avanza(t, &mut caso);
            let d = mira(&st, 0, t);
            assert_eq!(st.colpo(t, d, &mut caso), Some(true));
        }
        assert_eq!(st.uccisioni, 0);
        assert!((st.danno - 900.0).abs() < 1e-9);
        assert!((st.punteggio() - 900.0).abs() < 1e-9);
        // Guardando in alto si manca.
        assert_eq!(st.colpo(t, DVec3::Y, &mut caso), Some(false));
        assert!((st.precisione().unwrap() - 100.0 / 101.0).abs() < 1e-12);
    }

    #[test]
    fn un_bersaglio_con_vita_muore_e_rinasce_e_il_caricatore_si_ricarica() {
        let testo = SMOOTHBOT
            .replace("[giro]\ninvincibili = true", "[giro]")
            .replace("[giro]\r\ninvincibili = true", "[giro]")
            .replace("per_danno = 1.0", "per_uccisione = 1.0")
            .replace("vita = 300.0", "vita = 20.0")
            .replace("automatica = true", "automatica = true\ncaricatore = 5\nricarica_s = 1.0");
        let (mut st, mut caso) = stato(&testo);
        assert!(!st.k.invincibili);
        let d = mira(&st, 0, 0.0);
        // 9 + 9 + 9: al terzo colpo muore.
        for (i, t) in [0.0, 0.05, 0.1].into_iter().enumerate() {
            assert_eq!(st.colpo(t, if i < 2 { d } else { mira(&st, 0, t) }, &mut caso), Some(true));
        }
        assert_eq!(st.uccisioni, 1);
        assert!((st.danno - 20.0).abs() < 1e-9, "il danno oltre la vita non conta: {}", st.danno);
        // Altri due colpi (a vuoto) e il caricatore da 5 è finito: per un secondo non si spara.
        st.colpo(0.15, DVec3::Y, &mut caso);
        st.colpo(0.2, DVec3::Y, &mut caso);
        assert_eq!(st.colpo(0.25, DVec3::Y, &mut caso), None);
        assert_eq!(st.colpo(1.19, DVec3::Y, &mut caso), None);
        assert_eq!(st.colpo(1.21, DVec3::Y, &mut caso), Some(false));
        assert_eq!(st.punteggio(), 1.0);
    }

    #[test]
    fn finite_le_vite_il_giro_finisce() {
        let testo = SMOOTHBOT
            .replace("[giro]\ninvincibili = true", "[giro]\nvite = 2")
            .replace("[giro]\r\ninvincibili = true", "[giro]\nvite = 2")
            .replace("vita = 300.0", "vita = 1.0");
        let (mut st, mut caso) = stato(&testo);
        assert!(!st.finiti());
        let d = mira(&st, 0, 0.0);
        st.colpo(0.0, d, &mut caso);
        assert!(!st.finiti(), "c'è ancora la seconda vita");
        let d = mira(&st, 0, 0.1);
        st.colpo(0.1, d, &mut caso);
        assert!(st.finiti());
        assert_eq!(st.uccisioni, 2);
    }
}
