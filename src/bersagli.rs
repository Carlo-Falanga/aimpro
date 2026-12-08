//! I bersagli in metri degli scenari di KovaaK's: corpi che corrono, cambiano direzione, saltano e cadono.
//!
//! Come per le sfere del giro, la posizione è una formula del tempo (`Tratto::posizione`), la stessa nello shader:
//! la scheda video riceve un tratto nuovo solo a un evento (cambio di strafe, salto, atterraggio, parete), mai a ogni
//! frame. Dentro un tratto la velocità orizzontale va verso quella voluta con accelerazione costante e poi resta
//! costante; in aria la quota segue la parabola della gravità. Nessuna allocazione: tutto sta in strutture `Copy`.
//!
//! Il tempo qui è quello dei bersagli (il tempo di gioco per il `Timescale` dello scenario), in secondi.

// Collegato al giro nei commit che seguono (arma, punteggio, formato).

use glam::{DVec2, DVec3};

use crate::giro::Caso;

/// Metri per unità di KovaaK's (le stanze, misurate sulle mappe 1wall: 2048 u x 1,2 = 12,3 m).
pub const METRI_PER_U: f64 = 0.005;
/// La gravità di Unreal per `Gravity = 1`, in u/s^2 (980 cm/s^2).
pub const GRAVITA_U: f64 = 980.0;
/// Quanti eventi al massimo per bersaglio in un `avanza`: un frame lungo (una pausa del PC) non blocca il giro.
const MAX_EVENTI: usize = 64;

/// Come si muove un corpo (dal `[Character Profile]`), già in metri e secondi.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moto {
    /// Velocità massima a terra, m/s.
    pub velocita: f64,
    /// Accelerazione a terra, m/s^2 (0 = cambia velocità di colpo).
    pub accelerazione: f64,
    /// Frazione dell'accelerazione che resta in aria (`AirControl`).
    pub controllo_in_aria: f64,
    /// Gravità, m/s^2 (0 = vola: resta alla quota a cui è nato).
    pub gravita: f64,
    /// Velocità verticale del salto, m/s (0 = non salta).
    pub salto: f64,
    /// Rimbalza sulle pareti invece di fermarsi e cambiare verso.
    pub rimbalzo: bool,
    /// Moltiplica la velocità di lato (`StrafeSpeedMult`).
    pub mult_lato: f64,
}

/// Quando cambia direzione e quando salta (dal `[Dodge Profile]`), in secondi e metri.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Schivata {
    pub lato: bool,
    pub avanti: bool,
    pub lato_min: f64,
    pub lato_max: f64,
    /// Allungano i tratti verso sinistra e verso destra (`LeftStrafeTimeMult`, `RightStrafeTimeMult`).
    pub mult_sinistra: f64,
    pub mult_destra: f64,
    pub avanti_min: f64,
    pub avanti_max: f64,
    /// Pausa fermo a ogni cambio di lato.
    pub pausa_min: f64,
    pub pausa_max: f64,
    /// Probabilità di saltare a ogni occasione, e tempo fra due occasioni.
    pub salto_prob: f64,
    pub salto_min: f64,
    pub salto_max: f64,
    /// La fascia di distanza dal giocatore in cui vuole restare (in orizzontale).
    pub distanza_min: f64,
    pub distanza_max: f64,
}

/// Il rettangolo del pavimento in cui sta il centro del corpo (la stanza meno il raggio del corpo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recinto {
    pub x: (f64, f64),
    pub z: (f64, f64),
}

/// Un pezzo di moto: dall'istante `t0`, posizione e velocità iniziali, velocità orizzontale voluta raggiunta con
/// accelerazione `acc`, gravità `g` (0 a terra).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tratto {
    pub t0: f64,
    /// I piedi del corpo (al centro della base).
    pub p0: DVec3,
    pub v0: DVec3,
    /// Velocità orizzontale voluta (x, z).
    pub voluta: DVec2,
    pub acc: f64,
    pub g: f64,
}

impl Tratto {
    /// Quanto dura la fase in cui la velocità orizzontale cambia.
    fn fase(&self) -> (DVec2, f64) {
        let dv = self.voluta - DVec2::new(self.v0.x, self.v0.z);
        let l = dv.length();
        if l < 1e-12 || self.acc <= 0.0 { (DVec2::ZERO, 0.0) } else { (dv / l * self.acc, l / self.acc) }
    }

    pub fn posizione(&self, t: f64) -> DVec3 {
        let dt = (t - self.t0).max(0.0);
        let (a, ta) = self.fase();
        let v0 = DVec2::new(self.v0.x, self.v0.z);
        let o = if dt < ta {
            v0 * dt + 0.5 * a * dt * dt
        } else {
            v0 * ta + 0.5 * a * ta * ta + self.voluta * (dt - ta)
        };
        let y = self.p0.y + self.v0.y * dt - 0.5 * self.g * dt * dt;
        DVec3::new(self.p0.x + o.x, y, self.p0.z + o.y)
    }

    pub fn velocita(&self, t: f64) -> DVec3 {
        let dt = (t - self.t0).max(0.0);
        let (a, ta) = self.fase();
        let v = if dt < ta { DVec2::new(self.v0.x, self.v0.z) + a * dt } else { self.voluta };
        DVec3::new(v.x, self.v0.y - self.g * dt, v.y)
    }

    /// Il primo istante dopo `t0` in cui la coordinata orizzontale `asse` (0 = x, 1 = z) esce da `(lo, hi)`.
    fn uscita(&self, asse: usize, lo: f64, hi: f64) -> Option<f64> {
        let (a, ta) = self.fase();
        let (x0, v0, ax, vt) = if asse == 0 {
            (self.p0.x, self.v0.x, a.x, self.voluta.x)
        } else {
            (self.p0.z, self.v0.z, a.y, self.voluta.y)
        };
        // Già sulla parete (o oltre) e diretto fuori: esce subito. Le radici a dt = 0 qui sotto non contano, se no
        // un corpo nato sul bordo la attraverserebbe.
        let fuori = |v: f64, a: f64| if v.abs() > 1e-9 { v } else { a };
        // Senza accelerazione (ta = 0) la velocità è subito quella voluta.
        let verso = if ta <= 0.0 { vt } else { fuori(v0, ax) };
        if (x0 <= lo + 1e-9 && verso < 0.0) || (x0 >= hi - 1e-9 && verso > 0.0) {
            return Some(self.t0);
        }
        let mut migliore: Option<f64> = None;
        let mut prendi = |dt: f64| {
            if dt > 1e-9 && migliore.is_none_or(|m| dt < m) {
                migliore = Some(dt);
            }
        };
        // Fase che accelera: x0 + v0 dt + ax dt²/2 = limite.
        for limite in [lo, hi] {
            for dt in radici(0.5 * ax, v0, x0 - limite) {
                if dt <= ta {
                    // Solo se va davvero verso fuori in quel punto.
                    let v = v0 + ax * dt;
                    if (limite == lo && v < 0.0) || (limite == hi && v > 0.0) {
                        prendi(dt);
                    }
                }
            }
        }
        // Fase a velocità costante.
        let x1 = x0 + v0 * ta + 0.5 * ax * ta * ta;
        if vt > 1e-12 {
            prendi(ta + (hi - x1) / vt);
        } else if vt < -1e-12 {
            prendi(ta + (lo - x1) / vt);
        }
        migliore.map(|dt| self.t0 + dt)
    }

    /// L'istante in cui tocca terra (quota 0), se è in aria.
    fn atterraggio(&self) -> Option<f64> {
        if self.g <= 0.0 {
            return None;
        }
        let (y0, vy, g) = (self.p0.y, self.v0.y, self.g);
        let d = vy * vy + 2.0 * g * y0.max(0.0);
        Some(self.t0 + (vy + d.sqrt()) / g)
    }
}

/// Le radici reali di a t² + b t + c = 0 (una sola se a = 0).
fn radici(a: f64, b: f64, c: f64) -> [f64; 2] {
    if a.abs() < 1e-12 {
        if b.abs() < 1e-12 {
            return [-1.0, -1.0];
        }
        return [-c / b, -1.0];
    }
    let d = b * b - 4.0 * a * c;
    if d < 0.0 {
        return [-1.0, -1.0];
    }
    let s = d.sqrt();
    [(-b - s) / (2.0 * a), (-b + s) / (2.0 * a)]
}

/// Un bersaglio che si muove: il tratto in corso e quello che gli serve per decidere il prossimo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corpo {
    pub tratto: Tratto,
    /// Verso di lato (-1 sinistra, 0 fermo, 1 destra) e avanti (-1 si allontana, 1 si avvicina).
    lato: f64,
    avanti: f64,
    cambio_lato: f64,
    cambio_avanti: f64,
    /// Fino a quando sta fermo nella pausa di un cambio di lato.
    pausa_fino: f64,
    prossimo_salto: f64,
    in_aria: bool,
}

impl Corpo {
    /// Un corpo fermo nei piedi `p` all'istante `t`, che comincia a muoversi subito.
    pub fn nasce(p: DVec3, t: f64, m: &Moto, s: &Schivata, occhio: DVec3, caso: &mut Caso) -> Corpo {
        let mut c = Corpo {
            tratto: Tratto {
                t0: t,
                p0: p,
                v0: DVec3::ZERO,
                voluta: DVec2::ZERO,
                acc: m.accelerazione,
                g: 0.0,
            },
            lato: if caso.prossimo() < 0.5 { -1.0 } else { 1.0 },
            avanti: 0.0,
            cambio_lato: t + fra(caso, s.lato_min, s.lato_max),
            cambio_avanti: t + fra(caso, s.avanti_min, s.avanti_max),
            pausa_fino: t,
            prossimo_salto: t + fra(caso, s.salto_min, s.salto_max),
            in_aria: p.y > 1e-6 && m.gravita > 0.0,
        };
        c.avanti = c.scegli_avanti(p, s, occhio, caso);
        c.nuovo_tratto(t, p, DVec3::ZERO, m, s, occhio);
        c
    }

    pub fn posizione(&self, t: f64) -> DVec3 {
        self.tratto.posizione(t)
    }

    /// Porta il corpo all'istante `t`, eseguendo gli eventi in ordine; dice se il tratto è cambiato.
    pub fn avanza(
        &mut self,
        t: f64,
        m: &Moto,
        s: &Schivata,
        r: &Recinto,
        occhio: DVec3,
        caso: &mut Caso,
    ) -> bool {
        let mut cambiato = false;
        for _ in 0..MAX_EVENTI {
            let (te, evento) = self.prossimo_evento(m, s, r);
            if te > t {
                break;
            }
            self.esegui(te, evento, m, s, r, occhio, caso);
            cambiato = true;
        }
        cambiato
    }

    fn prossimo_evento(&self, m: &Moto, s: &Schivata, r: &Recinto) -> (f64, Evento) {
        let mut migliore = (f64::INFINITY, Evento::Lato);
        let mut prendi = |t: f64, e: Evento| {
            if t < migliore.0 {
                migliore = (t, e);
            }
        };
        if s.lato {
            prendi(self.cambio_lato, Evento::Lato);
        }
        if self.pausa_fino > self.tratto.t0 {
            prendi(self.pausa_fino, Evento::FinePausa);
        }
        if s.avanti {
            prendi(self.cambio_avanti, Evento::Avanti);
        }
        if self.in_aria {
            if let Some(t) = self.tratto.atterraggio() {
                prendi(t, Evento::Atterra);
            }
        } else if m.salto > 0.0 && m.gravita > 0.0 && s.salto_prob > 0.0 {
            prendi(self.prossimo_salto, Evento::Salto);
        }
        if let Some(t) = self.tratto.uscita(0, r.x.0, r.x.1) {
            prendi(t, Evento::PareteX);
        }
        if let Some(t) = self.tratto.uscita(1, r.z.0, r.z.1) {
            prendi(t, Evento::PareteZ);
        }
        migliore
    }

    #[allow(clippy::too_many_arguments)]
    fn esegui(
        &mut self,
        t: f64,
        e: Evento,
        m: &Moto,
        s: &Schivata,
        r: &Recinto,
        occhio: DVec3,
        caso: &mut Caso,
    ) {
        let mut p = self.tratto.posizione(t);
        let mut v = self.tratto.velocita(t);
        match e {
            Evento::Lato => {
                self.lato = -self.lato;
                if self.lato == 0.0 {
                    self.lato = 1.0;
                }
                let mult = if self.lato < 0.0 { s.mult_sinistra } else { s.mult_destra };
                self.cambio_lato = t + fra(caso, s.lato_min, s.lato_max) * mult;
                self.pausa_fino = t + fra(caso, s.pausa_min, s.pausa_max);
            }
            Evento::FinePausa => self.pausa_fino = t,
            Evento::Avanti => {
                self.avanti = self.scegli_avanti(p, s, occhio, caso);
                self.cambio_avanti = t + fra(caso, s.avanti_min, s.avanti_max);
            }
            Evento::Salto => {
                if caso.prossimo() < s.salto_prob {
                    v.y = m.salto;
                    self.in_aria = true;
                }
                self.prossimo_salto = t + fra(caso, s.salto_min, s.salto_max);
            }
            Evento::Atterra => {
                p.y = 0.0;
                v.y = 0.0;
                self.in_aria = false;
                self.prossimo_salto = self.prossimo_salto.max(t);
            }
            Evento::PareteX | Evento::PareteZ => {
                // Contro la parete: la velocità verso fuori si annulla (o si rovescia) e il verso che spingeva
                // fuori cambia, così il corpo torna dentro invece di restare appoggiato.
                let (lo, hi) = if e == Evento::PareteX { r.x } else { r.z };
                let asse = if e == Evento::PareteX { 0 } else { 2 };
                p[asse] = p[asse].clamp(lo, hi);
                v[asse] = if m.rimbalzo { -v[asse] } else { 0.0 };
                let fuori = if (p[asse] - lo).abs() < (p[asse] - hi).abs() { -1.0 } else { 1.0 };
                let (dl, da) = self.direzioni(p, occhio);
                if self.lato * dl[if asse == 0 { 0 } else { 1 }] * fuori > 0.0 {
                    self.lato = -self.lato;
                }
                if self.avanti * da[if asse == 0 { 0 } else { 1 }] * fuori > 0.0 {
                    self.avanti = -self.avanti;
                }
            }
        }
        self.nuovo_tratto(t, p, v, m, s, occhio);
    }

    /// Le direzioni orizzontali (x, z) "di lato" (verso destra per il giocatore) e "avanti" (verso il giocatore).
    fn direzioni(&self, p: DVec3, occhio: DVec3) -> (DVec2, DVec2) {
        let verso = DVec2::new(occhio.x - p.x, occhio.z - p.z);
        let avanti = if verso.length() > 1e-9 { verso.normalize() } else { DVec2::new(0.0, 1.0) };
        // Per chi guarda il bersaglio (verso -avanti), la destra è avanti ruotato di 90°.
        let lato = DVec2::new(-avanti.y, avanti.x);
        (lato, avanti)
    }

    fn scegli_avanti(&self, p: DVec3, s: &Schivata, occhio: DVec3, caso: &mut Caso) -> f64 {
        if !s.avanti {
            return 0.0;
        }
        let d = DVec2::new(occhio.x - p.x, occhio.z - p.z).length();
        if d > s.distanza_max {
            1.0
        } else if d < s.distanza_min || caso.prossimo() < 0.5 {
            -1.0
        } else {
            1.0
        }
    }

    fn nuovo_tratto(&mut self, t: f64, p: DVec3, v: DVec3, m: &Moto, s: &Schivata, occhio: DVec3) {
        let (dl, da) = self.direzioni(p, occhio);
        let fermo = t < self.pausa_fino;
        let lato = if s.lato && !fermo { self.lato * m.mult_lato } else { 0.0 };
        let avanti = if s.avanti { self.avanti } else { 0.0 };
        let mut voluta = dl * lato + da * avanti;
        if voluta.length() > 1e-9 {
            voluta = voluta.normalize() * m.velocita * voluta.length().min(1.0);
        }
        let in_aria = self.in_aria;
        // In aria senza controllo la velocità orizzontale resta quella che c'è: niente svolte di colpo.
        if in_aria && m.accelerazione * m.controllo_in_aria <= 0.0 {
            voluta = DVec2::new(v.x, v.z);
        }
        self.tratto = Tratto {
            t0: t,
            p0: p,
            v0: v,
            voluta,
            acc: if in_aria { m.accelerazione * m.controllo_in_aria } else { m.accelerazione },
            g: if in_aria { m.gravita } else { 0.0 },
        };
        if !in_aria {
            self.tratto.v0.y = 0.0;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Evento {
    Lato,
    FinePausa,
    Avanti,
    Salto,
    Atterra,
    PareteX,
    PareteZ,
}

/// La forma del corpo (`MainBBType`), con i piedi nell'origine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Forma {
    /// Ellissoide di rivoluzione: raggio in orizzontale, metà altezza in verticale.
    Ellissoide,
    /// Cilindro verticale con le basi piatte.
    Cilindro,
    /// Scatola allineata agli assi, larga due raggi.
    Scatola,
    /// Capsula verticale: un cilindro chiuso da due mezze sfere del suo raggio, alta in tutto `altezza` (il
    /// "Cylindrical" di KovaaK's, la capsula di Unreal). Alta quanto il diametro è una sfera.
    Capsula,
}

/// Il corpo che si colpisce, in metri.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sagoma {
    pub forma: Forma,
    pub altezza: f64,
    pub raggio: f64,
    /// La testa: una sfera di questo raggio col centro `testa_su` sopra i piedi (0 = niente testa).
    pub testa: f64,
    pub testa_su: f64,
}

/// Dove un raggio colpisce un corpo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colpo {
    /// Distanza lungo il raggio.
    pub t: f64,
    pub testa: bool,
}

impl Sagoma {
    /// Il raggio da `o` lungo `d` (unitario) contro il corpo coi piedi in `piedi`, allargato di `margine` (il
    /// `HitscanRadius` dell'arma).
    pub fn colpo(&self, piedi: DVec3, o: DVec3, d: DVec3, margine: f64) -> Option<Colpo> {
        let r = self.raggio + margine;
        let meta = self.altezza / 2.0 + margine;
        let c = piedi + DVec3::Y * (self.altezza / 2.0);
        let corpo = match self.forma {
            Forma::Ellissoide => {
                // Si schiaccia l'asse y così l'ellissoide diventa una sfera di raggio r.
                let k = r / meta.max(1e-9);
                let s = DVec3::new(1.0, k, 1.0);
                let (os, ds) = ((o - c) * s, d * s);
                sfera(os, ds, r)
            }
            Forma::Cilindro => cilindro(o - c, d, r, meta),
            Forma::Scatola => scatola(o - c, d, DVec3::new(r, meta, r)),
            Forma::Capsula => capsula(o - c, d, r, (meta - r).max(0.0)),
        };
        let testa = if self.testa > 0.0 {
            sfera(o - (piedi + DVec3::Y * self.testa_su), d, self.testa + margine)
        } else {
            None
        };
        match (corpo, testa) {
            (Some(a), Some(b)) if b < a => Some(Colpo { t: b, testa: true }),
            (Some(a), _) => Some(Colpo { t: a, testa: false }),
            (None, Some(b)) => Some(Colpo { t: b, testa: true }),
            (None, None) => None,
        }
    }
}

/// Il primo punto davanti all'origine in cui `o + t d` entra nella sfera di raggio `r` centrata nell'origine (con `d`
/// anche non unitario: `t` è in unità di `d`).
fn sfera(o: DVec3, d: DVec3, r: f64) -> Option<f64> {
    let a = d.length_squared();
    let b = o.dot(d);
    let c = o.length_squared() - r * r;
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    let t0 = (-b - s) / a;
    let t1 = (-b + s) / a;
    if t1 < 0.0 { None } else { Some(t0.max(0.0)) }
}

/// Capsula verticale di raggio `r` centrata nell'origine, coi centri delle mezze sfere a ±`h`: l'unione di un
/// cilindro e di due sfere, quindi si entra nel primo dei tre.
fn capsula(o: DVec3, d: DVec3, r: f64, h: f64) -> Option<f64> {
    let su = DVec3::Y * h;
    [cilindro(o, d, r, h), sfera(o - su, d, r), sfera(o + su, d, r)].into_iter().flatten().reduce(f64::min)
}

/// Cilindro verticale di raggio `r` e metà altezza `h` centrato nell'origine.
fn cilindro(o: DVec3, d: DVec3, r: f64, h: f64) -> Option<f64> {
    // L'intervallo di t dentro il cilindro infinito, intersecato con quello fra le due basi.
    let (a, b, c) = (d.x * d.x + d.z * d.z, o.x * d.x + o.z * d.z, o.x * o.x + o.z * o.z - r * r);
    let (mut lo, mut hi) = if a < 1e-12 {
        if c > 0.0 {
            return None;
        }
        (f64::NEG_INFINITY, f64::INFINITY)
    } else {
        let disc = b * b - a * c;
        if disc < 0.0 {
            return None;
        }
        let s = disc.sqrt();
        ((-b - s) / a, (-b + s) / a)
    };
    if d.y.abs() < 1e-12 {
        if o.y.abs() > h {
            return None;
        }
    } else {
        let (t1, t2) = ((-h - o.y) / d.y, (h - o.y) / d.y);
        lo = lo.max(t1.min(t2));
        hi = hi.min(t1.max(t2));
    }
    if lo > hi || hi < 0.0 { None } else { Some(lo.max(0.0)) }
}

/// Scatola di metà lati `m` centrata nell'origine.
fn scatola(o: DVec3, d: DVec3, m: DVec3) -> Option<f64> {
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            if o[i].abs() > m[i] {
                return None;
            }
        } else {
            let (t1, t2) = ((-m[i] - o[i]) / d[i], (m[i] - o[i]) / d[i]);
            lo = lo.max(t1.min(t2));
            hi = hi.min(t1.max(t2));
        }
    }
    if lo > hi || hi < 0.0 { None } else { Some(lo.max(0.0)) }
}

/// Un numero a caso fra `a` e `b`.
fn fra(caso: &mut Caso, a: f64, b: f64) -> f64 {
    a + (b - a).max(0.0) * caso.prossimo()
}

#[cfg(test)]
mod test {
    use super::*;

    fn moto() -> Moto {
        // SmoothBot: 1300 u/s, 9000 u/s^2, gravità 3, salto 800 u/s, AirControl 0,25.
        Moto {
            velocita: 1300.0 * METRI_PER_U,
            accelerazione: 9000.0 * METRI_PER_U,
            controllo_in_aria: 0.25,
            gravita: 3.0 * GRAVITA_U * METRI_PER_U,
            salto: 800.0 * METRI_PER_U,
            rimbalzo: false,
            mult_lato: 1.0,
        }
    }

    fn schivata() -> Schivata {
        Schivata {
            lato: true,
            avanti: true,
            lato_min: 1.0,
            lato_max: 1.5,
            mult_sinistra: 1.2,
            mult_destra: 1.2,
            avanti_min: 0.4,
            avanti_max: 1.5,
            pausa_min: 0.0,
            pausa_max: 0.0,
            salto_prob: 0.33,
            salto_min: 0.05,
            salto_max: 0.5,
            distanza_min: 800.0 * METRI_PER_U,
            distanza_max: 3500.0 * METRI_PER_U,
        }
    }

    const RECINTO: Recinto = Recinto { x: (-8.0, 8.0), z: (-16.0, -2.0) };
    const OCCHIO: DVec3 = DVec3::new(0.0, 1.1, 0.0);

    #[test]
    fn un_corpo_sulla_parete_che_va_fuori_esce_subito() {
        let tr = Tratto {
            t0: 2.0,
            p0: DVec3::new(1.0, 0.0, 0.0),
            v0: DVec3::ZERO,
            voluta: DVec2::new(3.0, 0.0),
            acc: 10.0,
            g: 0.0,
        };
        assert_eq!(tr.uscita(0, -1.0, 1.0), Some(2.0));
        // Diretto dentro: nessuna uscita subito.
        let dentro = Tratto { voluta: DVec2::new(-3.0, 0.0), ..tr };
        assert!(dentro.uscita(0, -1.0, 1.0).is_none_or(|t| t > 2.0));
    }

    #[test]
    fn senza_accelerazione_un_corpo_sulla_parete_esce_subito() {
        let tr = Tratto {
            t0: 1.0,
            p0: DVec3::new(-1.0, 0.0, 0.0),
            v0: DVec3::ZERO,
            voluta: DVec2::new(-2.0, 0.0),
            acc: 0.0,
            g: 0.0,
        };
        assert_eq!(tr.uscita(0, -1.0, 1.0), Some(1.0));
    }

    #[test]
    fn i_colpi_sulle_forme() {
        let o = DVec3::new(0.0, 1.0, 0.0);
        let piedi = DVec3::new(0.0, 0.0, -10.0);
        let avanti = DVec3::new(0.0, 0.0, -1.0);
        for forma in [Forma::Ellissoide, Forma::Cilindro, Forma::Scatola, Forma::Capsula] {
            let s = Sagoma { forma, altezza: 2.0, raggio: 0.5, testa: 0.0, testa_su: 0.0 };
            // Al centro: entra a 10 - 0,5 m.
            let c = s.colpo(piedi, o, avanti, 0.0).unwrap();
            assert!((c.t - 9.5).abs() < 1e-9, "{forma:?} {}", c.t);
            assert!(!c.testa);
            // Di lato, appena fuori: niente; col margine dell'arma sì.
            let d = (DVec3::new(0.55, 1.0, -10.0) - o).normalize();
            assert!(s.colpo(piedi, o, d, 0.0).is_none(), "{forma:?}");
            assert!(s.colpo(piedi, o, d, 0.1).is_some(), "{forma:?}");
            // Sopra la testa del corpo (a 2,1 m): niente.
            let su = (DVec3::new(0.0, 2.1, -10.0) - o).normalize();
            assert!(s.colpo(piedi, o, su, 0.0).is_none(), "{forma:?}");
        }
        // Il cilindro ha gli spigoli, l'ellissoide no: vicino all'angolo in alto solo il cilindro (e la scatola).
        let angolo = (DVec3::new(0.45, 1.9, -10.0) - o).normalize();
        let cil = Sagoma { forma: Forma::Cilindro, altezza: 2.0, raggio: 0.5, testa: 0.0, testa_su: 0.0 };
        let ell = Sagoma { forma: Forma::Ellissoide, ..cil };
        assert!(cil.colpo(piedi, o, angolo, 0.0).is_some());
        assert!(ell.colpo(piedi, o, angolo, 0.0).is_none());
        // La capsula ha la cima tonda: all'angolo niente, al centro della cima sì, come la sfera.
        let cap = Sagoma { forma: Forma::Capsula, ..cil };
        assert!(cap.colpo(piedi, o, angolo, 0.0).is_none());
        let cima = (DVec3::new(0.0, 1.95, -10.0) - o).normalize();
        assert!(cap.colpo(piedi, o, cima, 0.0).is_some());
        // Alta quanto il diametro è una sfera: entra dove entra la sfera.
        let palla = Sagoma { forma: Forma::Capsula, altezza: 1.0, raggio: 0.5, testa: 0.0, testa_su: 0.0 };
        let sfera = Sagoma { forma: Forma::Ellissoide, ..palla };
        for y in [0.1, 0.3, 0.5, 0.8, 0.95] {
            for x in [0.0, 0.2, 0.4, 0.49] {
                let d = (DVec3::new(x, y, -10.0) - o).normalize();
                let (a, b) = (palla.colpo(piedi, o, d, 0.0), sfera.colpo(piedi, o, d, 0.0));
                assert_eq!(a.is_some(), b.is_some(), "{x} {y}");
                if let (Some(a), Some(b)) = (a, b) {
                    assert!((a.t - b.t).abs() < 1e-9, "{x} {y}");
                }
            }
        }
        // La testa sopra il corpo.
        let con_testa = Sagoma { testa: 0.25, testa_su: 2.2, ..cil };
        let alla_testa = (DVec3::new(0.0, 2.3, -10.0) - o).normalize();
        assert!(con_testa.colpo(piedi, o, alla_testa, 0.0).unwrap().testa);
        // Dietro le spalle non si colpisce.
        assert!(cil.colpo(piedi, o, -avanti, 0.0).is_none());
    }

    #[test]
    fn la_velocita_arriva_al_massimo_e_poi_resta() {
        let t = Tratto {
            t0: 1.0,
            p0: DVec3::ZERO,
            v0: DVec3::ZERO,
            voluta: DVec2::new(6.5, 0.0),
            acc: 45.0,
            g: 0.0,
        };
        let ta = 6.5 / 45.0;
        assert!((t.velocita(1.0 + ta / 2.0).x - 3.25).abs() < 1e-9);
        assert!((t.velocita(3.0).x - 6.5).abs() < 1e-9);
        // Posizione continua alla fine della fase che accelera.
        let a = t.posizione(1.0 + ta - 1e-7);
        let b = t.posizione(1.0 + ta + 1e-7);
        assert!((a - b).length() < 1e-5);
        assert!((t.posizione(1.0 + ta).x - 0.5 * 45.0 * ta * ta).abs() < 1e-9);
    }

    #[test]
    fn la_parabola_atterra_a_terra() {
        let t =
            Tratto { t0: 0.0, p0: DVec3::ZERO, v0: DVec3::new(0.0, 4.0, 0.0), g: 14.7, ..Tratto::default() };
        let ta = t.atterraggio().unwrap();
        assert!((ta - 2.0 * 4.0 / 14.7).abs() < 1e-9);
        assert!(t.posizione(ta).y.abs() < 1e-9);
        assert!(t.posizione(ta / 2.0).y > 0.5);
    }

    #[test]
    fn l_uscita_dal_recinto_si_trova_anche_mentre_accelera() {
        let t = Tratto {
            t0: 0.0,
            p0: DVec3::new(7.9, 0.0, -5.0),
            v0: DVec3::ZERO,
            voluta: DVec2::new(6.5, 0.0),
            acc: 45.0,
            g: 0.0,
        };
        let u = t.uscita(0, -8.0, 8.0).unwrap();
        assert!((t.posizione(u).x - 8.0).abs() < 1e-9);
        // Verso il centro non esce prima di arrivare dall'altra parte.
        let t2 = Tratto { voluta: DVec2::new(-6.5, 0.0), ..t };
        let u2 = t2.uscita(0, -8.0, 8.0).unwrap();
        assert!((t2.posizione(u2).x + 8.0).abs() < 1e-9);
    }

    #[test]
    fn un_corpo_resta_nel_recinto_a_terra_e_nella_fascia() {
        let (m, s) = (moto(), schivata());
        let mut caso = Caso::new(7);
        let mut c = Corpo::nasce(DVec3::new(0.0, 0.0, -10.0), 0.0, &m, &s, OCCHIO, &mut caso);
        let mut eventi = 0;
        let mut salti = 0;
        let mut in_aria_prima = false;
        let mut lontano = 0;
        for i in 1..=60_000 {
            let t = i as f64 / 1000.0;
            if c.avanza(t, &m, &s, &RECINTO, OCCHIO, &mut caso) {
                eventi += 1;
            }
            let p = c.posizione(t);
            assert!(p.x >= -8.0 - 1e-6 && p.x <= 8.0 + 1e-6, "x = {} a {t}", p.x);
            assert!(p.z >= -16.0 - 1e-6 && p.z <= -2.0 + 1e-6, "z = {} a {t}", p.z);
            assert!(p.y >= -1e-6, "y = {} a {t}", p.y);
            if c.in_aria && !in_aria_prima {
                salti += 1;
            }
            in_aria_prima = c.in_aria;
            let d = DVec2::new(p.x, p.z).length();
            if !(s.distanza_min - 1.0..=s.distanza_max + 1.0).contains(&d) {
                lontano += 1;
            }
        }
        // In un minuto: decine di cambi, qualche salto, quasi sempre nella fascia.
        assert!(eventi > 60, "{eventi}");
        assert!(salti > 5, "{salti}");
        assert!(lontano < 3000, "{lontano}");
    }

    #[test]
    fn un_corpo_senza_gravita_vola_alla_sua_quota() {
        let m = Moto { gravita: 0.0, salto: 0.0, ..moto() };
        let s = Schivata { avanti: false, ..schivata() };
        let mut caso = Caso::new(3);
        let mut c = Corpo::nasce(DVec3::new(0.0, 3.0, -10.0), 0.0, &m, &s, OCCHIO, &mut caso);
        for i in 1..=10_000 {
            let t = i as f64 / 1000.0;
            c.avanza(t, &m, &s, &RECINTO, OCCHIO, &mut caso);
            assert!((c.posizione(t).y - 3.0).abs() < 1e-9);
        }
    }

    #[test]
    fn la_posizione_e_continua_agli_eventi() {
        let (m, s) = (moto(), schivata());
        let mut caso = Caso::new(11);
        let mut c = Corpo::nasce(DVec3::new(2.0, 0.0, -6.0), 0.0, &m, &s, OCCHIO, &mut caso);
        let mut prima = c.posizione(0.0);
        for i in 1..=20_000 {
            let t = i as f64 / 2000.0;
            c.avanza(t, &m, &s, &RECINTO, OCCHIO, &mut caso);
            let p = c.posizione(t);
            // A 6,5 m/s in 0,5 ms si fanno 3,3 mm; con il salto un po' di più.
            assert!((p - prima).length() < 0.01, "salto di {} a {t}", (p - prima).length());
            prima = p;
        }
    }
}
