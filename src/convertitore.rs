//! Il convertitore dai file .sce di KovaaK's agli scenari di aimpro a bersagli in metri (`motore = "kovaaks"`).
//!
//! `aimpro --converti <cartella dei .sce> <cartella di uscita>` scrive un `.toml` per ogni file che si può giocare
//! e `rapporto.md` con quelli saltati e il motivo. Le misure: 1 unità di KovaaK's = 0,005 m (`METRI_PER_U`); la
//! mappa e i suoi punti anche per `MapScale`, i corpi, le armi e le velocità no. La stanza è la scatola che si vede
//! dall'occhio del giocatore (un raggio verso ognuno dei sei lati contro i brush della mappa).
//!
//! Non gira mai nel giro: alloca liberamente.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use glam::{DVec2, DVec3};

use crate::bersagli::{GRAVITA_U, METRI_PER_U};
use crate::kovaaks::{MAX_CORPI, MAX_PROFILI, MAX_PUNTI};

/// Una sezione del file (`[Bot Profile]`, `[Character Profile]`...): i suoi campi `chiave=valore`.
#[derive(Debug, Default)]
struct Sezione {
    tipo: String,
    campi: HashMap<String, String>,
}

impl Sezione {
    fn s(&self, k: &str) -> &str {
        self.campi.get(k).map_or("", |v| v.trim())
    }
    fn f(&self, k: &str) -> f64 {
        self.s(k).parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0)
    }
    fn b(&self, k: &str) -> bool {
        self.s(k).eq_ignore_ascii_case("true")
    }
    fn nome(&self) -> &str {
        self.s("Name")
    }
}

/// Un punto di comparsa della mappa: dove, e se è del giocatore (squadra B) o dei bersagli.
#[derive(Debug, Clone, Copy)]
struct Punto {
    p: DVec3,
    a: bool,
    b: bool,
}

#[derive(Debug, Default)]
struct Sce {
    testa: Sezione,
    sezioni: Vec<Sezione>,
    /// I brush della mappa come scatole (minimo, massimo), in unità della mappa.
    brush: Vec<(DVec3, DVec3)>,
    /// I tubi delle mappe JSON: centro della base, raggio, altezza (stanze rotonde).
    tubi: Vec<(DVec3, f64, f64)>,
    punti: Vec<Punto>,
    /// Le zone di comparsa dei bersagli delle mappe JSON (`SpawnVolume`): quante sono e quante ne sono tenute,
    /// già trasformate in punti dentro `punti`.
    zone: (usize, usize),
}

impl Sce {
    fn leggi(testo: &str) -> Sce {
        let mut sce = Sce::default();
        let mut righe = testo.lines();
        let mut attuale: Option<Sezione> = None;
        for r in righe.by_ref() {
            let r = r.trim_end_matches('\r');
            if r.starts_with("[Map Data]") {
                break;
            }
            if let Some(tipo) = r.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
                if let Some(s) = attuale.take() {
                    sce.sezioni.push(s);
                }
                attuale = Some(Sezione { tipo: tipo.to_string(), campi: HashMap::new() });
                continue;
            }
            if let Some((k, v)) = r.split_once('=') {
                let dove = attuale.as_mut().unwrap_or(&mut sce.testa);
                // Le chiavi ripetute: vale la prima (le sezioni non si mescolano).
                dove.campi.entry(k.trim().to_string()).or_insert_with(|| v.to_string());
            }
        }
        if let Some(s) = attuale.take() {
            sce.sezioni.push(s);
        }
        // La mappa: brush coi vertici, entità PlayerSpawn con la squadra.
        let resto: Vec<&str> = righe.collect();
        if resto.iter().find(|r| !r.trim().is_empty()).is_some_and(|r| r.trim_start().starts_with('{')) {
            sce.leggi_json(&resto.join(
                "
",
            ));
            return sce;
        }
        let mut i = 0;
        while i < resto.len() {
            let r = resto[i].trim_end_matches('\r');
            if r == "\tbrush" {
                i += 1;
                if i < resto.len() && resto[i].trim() == "vertices" {
                    i += 1;
                }
                let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
                let mut n = 0;
                while i < resto.len() && resto[i].starts_with("\t\t\t") {
                    let v: Vec<f64> = resto[i].split_whitespace().filter_map(|x| x.parse().ok()).collect();
                    if v.len() >= 3 {
                        let p = DVec3::new(v[0], v[1], v[2]);
                        lo = lo.min(p);
                        hi = hi.max(p);
                        n += 1;
                    }
                    i += 1;
                }
                if n > 0 {
                    sce.brush.push((lo, hi));
                }
                continue;
            }
            if r == "\tentity" {
                i += 1;
                let (mut tipo, mut pos, mut squadra_b, mut squadra_a) = ("", DVec3::ZERO, false, false);
                while i < resto.len() && resto[i].starts_with("\t\t") && !resto[i].starts_with("\t\t\t") {
                    let parti: Vec<&str> = resto[i].split_whitespace().collect();
                    match parti.as_slice() {
                        ["type", t, ..] => tipo = t,
                        [_, "position", x, y, z, ..] => {
                            pos = DVec3::new(
                                x.parse().unwrap_or(0.0),
                                y.parse().unwrap_or(0.0),
                                z.parse().unwrap_or(0.0),
                            )
                        }
                        [_, s, ..] if s.eq_ignore_ascii_case("teamB") => squadra_b = true,
                        [_, s, ..] if s.eq_ignore_ascii_case("teamA") => squadra_a = true,
                        _ => {}
                    }
                    i += 1;
                }
                if tipo == "PlayerSpawn" {
                    // Nei file letti la chiave teamB segna il giocatore e teamA i bersagli (1wall6targets: un punto
                    // teamB davanti a 3660 teamA sulla parete); un punto può valere per tutte e due.
                    sce.punti.push(Punto { p: pos, a: squadra_a, b: squadra_b });
                }
                continue;
            }
            i += 1;
        }
        sce
    }

    /// Le mappe nel formato JSON dell'editor nuovo di KovaaK's: z verso l'alto (qui diventa y); i cubi partono
    /// dall'angolo `location` e misurano `scale` × 100 unità; i tubi hanno la base centrata in `location`; i punti
    /// di comparsa hanno `TeamMask` 1 (il giocatore) o 2 (i bersagli).
    fn leggi_json(&mut self, testo: &str) {
        let Ok(j) = serde_json::from_str::<serde_json::Value>(testo) else {
            return;
        };
        let vettore = |v: &serde_json::Value| -> DVec3 {
            let n: Vec<f64> =
                v.as_str().unwrap_or("").split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if n.len() >= 3 { DVec3::new(n[0], n[1], n[2]) } else { DVec3::ZERO }
        };
        // Dal riferimento della mappa (z in alto) a quello dei .sce di prima (y in alto).
        let su_y = |v: DVec3| DVec3::new(v.x, v.z, v.y);
        let maschera = |o: &serde_json::Value| {
            o["properties"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["name"] == "TeamMask")
                .and_then(|p| p["value"].as_u64())
                .unwrap_or(0)
        };
        // Le zone di comparsa: come i brush partono dall'angolo `location`, misurano `scale` × 100 unità e
        // ruotano attorno a quell'angolo (VT domiClick e AvasiveTS: zone ad arco, simmetriche attorno al
        // giocatore solo così). Qui angolo, rotazione, misure e maschera; i punti dopo, quando si sa quante sono.
        let mut zone: Vec<(DVec3, glam::DQuat, DVec3, u64)> = Vec::new();
        for o in j.get("objects").and_then(|o| o.as_array()).into_iter().flatten() {
            let pos = vettore(&o["location"]);
            let scala = vettore(&o["scale"]);
            let rot = vettore(&o["rotation"]);
            match (o["type"].as_str(), o["mesh"].as_str(), o["name"].as_str()) {
                (Some("brush"), Some("Tube"), _) => {
                    self.tubi.push((su_y(pos), scala.x.max(scala.y) * 50.0, scala.z * 100.0));
                }
                (Some("brush"), _, _) => {
                    // L'ingombro della scatola ruotata attorno al suo angolo.
                    let q = glam::DQuat::from_euler(
                        glam::EulerRot::ZYX,
                        rot.z.to_radians(),
                        rot.y.to_radians(),
                        rot.x.to_radians(),
                    );
                    let m = scala * 100.0;
                    let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
                    for k in 0..8 {
                        let a = DVec3::new(
                            if k & 1 == 0 { 0.0 } else { m.x },
                            if k & 2 == 0 { 0.0 } else { m.y },
                            if k & 4 == 0 { 0.0 } else { m.z },
                        );
                        let p = su_y(pos + q * a);
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                    self.brush.push((lo, hi));
                }
                (Some("gameObject"), _, Some("SpawnPoint")) => {
                    let m = maschera(o);
                    self.punti.push(Punto { p: su_y(pos), a: m & 2 != 0, b: m & 1 != 0 });
                }
                (Some("gameObject"), _, Some("SpawnVolume")) => {
                    let q = glam::DQuat::from_euler(
                        glam::EulerRot::ZYX,
                        rot.z.to_radians(),
                        rot.y.to_radians(),
                        rot.x.to_radians(),
                    );
                    zone.push((pos, q, scala * 100.0, maschera(o)));
                }
                _ => {}
            }
        }
        // Ogni zona dei bersagli dà qualche punto in fila lungo il suo lato più lungo, a metà degli altri due:
        // con i punti dei bersagli già presenti al massimo MAX_PUNTI in tutto, così la comparsa resta a punti e
        // non diventa il parallelepipedo che le contiene tutte (che per le zone ad arco metterebbe bersagli davanti
        // e dietro all'arco). Con più zone che posti se ne tiene una ogni tanto, un punto ciascuna. Le zone del
        // solo giocatore danno un punto, il loro centro.
        let punto = |angolo: DVec3, q: glam::DQuat, m: DVec3, f: f64| {
            let lungo = if m.x.abs() >= m.y.abs() && m.x.abs() >= m.z.abs() {
                DVec3::X
            } else if m.y.abs() >= m.z.abs() {
                DVec3::Y
            } else {
                DVec3::Z
            };
            su_y(angolo + q * (m * 0.5 + lungo * m * (f - 0.5)))
        };
        let (dei_bersagli, del_giocatore): (Vec<_>, Vec<_>) = zone.iter().partition(|z| z.3 & 2 != 0);
        for (angolo, q, m, maschera) in del_giocatore {
            self.punti.push(Punto { p: punto(angolo, q, m, 0.5), a: false, b: maschera & 1 != 0 });
        }
        let posti = MAX_PUNTI.saturating_sub(self.punti.iter().filter(|p| p.a).count()).max(1);
        let tenute: Vec<_> = if dei_bersagli.len() > posti {
            (0..posti).map(|i| dei_bersagli[i * dei_bersagli.len() / posti]).collect()
        } else {
            dei_bersagli.clone()
        };
        let per_zona = (posti / tenute.len().max(1)).max(1);
        for (angolo, q, m, maschera) in &tenute {
            for i in 0..per_zona {
                let f = (i as f64 + 0.5) / per_zona as f64;
                self.punti.push(Punto { p: punto(*angolo, *q, *m, f), a: true, b: maschera & 1 != 0 });
            }
        }
        self.zone = (dei_bersagli.len(), tenute.len());
    }

    fn sezione(&self, tipo: &str, nome: &str) -> Option<&Sezione> {
        self.sezioni.iter().find(|s| s.tipo == tipo && s.nome().eq_ignore_ascii_case(nome.trim()))
    }
}

/// Uno scenario convertito: l'id, il testo del file e le approssimazioni fatte.
pub struct Convertito {
    pub id: String,
    pub nome: String,
    pub testo: String,
    pub note: Vec<String>,
}

/// L'id di aimpro dal nome: lettere minuscole, cifre e trattini.
pub fn id_da(nome: &str) -> String {
    let mut s = String::new();
    for c in nome.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-');
    format!("k-{}", &s[..s.len().min(96)]).trim_end_matches('-').to_string()
}

fn stringa(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

fn n(x: f64) -> String {
    // Quattro decimali bastano (decimi di millimetro) e il file resta corto.
    let v = (x * 10_000.0).round() / 10_000.0;
    if v == v.trunc() { format!("{v:.1}") } else { format!("{v}") }
}

/// Converte il testo di un file .sce; `nome_file` serve quando manca il nome. `Err` dice perché non si può giocare.
pub fn converti(testo: &str, nome_file: &str) -> Result<Convertito, String> {
    let sce = Sce::leggi(testo);
    let t = &sce.testa;
    let nome = if t.nome().is_empty() { nome_file.trim_end_matches(".sce") } else { t.nome() };
    let nome: String = nome.chars().take(100).collect();
    let mut note = Vec::new();
    let k = METRI_PER_U;
    let scala = if t.f("MapScale") > 0.0 { t.f("MapScale") } else { 1.0 };

    // Quello che aimpro non sa fare.
    if t.f("ScorePerDistance") > 0.0 {
        return Err("punteggio per distanza".into());
    }
    if t.f("ScoreLossPerDamageTaken") > 0.0 || t.f("ScoreLossPerDeath") > 0.0 {
        return Err("punti persi quando i bersagli colpiscono".into());
    }

    // Il giocatore: il suo personaggio dà l'occhio e l'arma.
    let giocatore = t.s("PlayerCharacters").split(';').next().unwrap_or("").trim_end_matches(".bot").trim();
    let car_g = sce
        .sezione("Character Profile", giocatore)
        .or_else(|| sce.sezioni.iter().find(|s| s.tipo == "Character Profile"))
        .ok_or("nessun personaggio del giocatore")?;
    let invincibile_giocatore = t.b("InvinciblePlayer") || car_g.b("InvinciblePlayer");
    let nome_arma =
        car_g.s("WeaponProfileNames").split(';').find(|x| !x.trim().is_empty()).unwrap_or("").trim();
    let arma = sce
        .sezione("Weapon Profile", nome_arma)
        .or_else(|| sce.sezioni.iter().find(|s| s.tipo == "Weapon Profile"))
        .ok_or("nessuna arma")?;
    if !arma.s("Type").eq_ignore_ascii_case("Hitscan") {
        return Err(format!("arma a proiettili ({})", arma.s("Type")));
    }
    let categoria_arma = arma.s("Category");
    if categoria_arma.eq_ignore_ascii_case("Charge") {
        return Err("arma a carica".into());
    }
    let automatica = categoria_arma.eq_ignore_ascii_case("FullyAuto");

    // I bersagli: una lista di .bot (uno per corpo in campo) o una rotazione .rot.
    // In una rotazione ogni voce di `AddedBots` è un bersaglio in campo (la stessa .rot ripetuta 18 volte = 18
    // bersagli insieme), e i profili della .rot si contano una volta sola.
    let mut profili: Vec<(String, u32)> = Vec::new();
    let mut rotazione = false;
    let mut a_caso = false;
    let mut in_campo = 0u32;
    for b in t.s("AddedBots").split(';').map(str::trim).filter(|x| !x.is_empty()) {
        in_campo += 1;
        if let Some(r) = b.strip_suffix(".rot") {
            let rot =
                sce.sezione("Bot Rotation Profile", r).ok_or_else(|| format!("rotazione {r} mancante"))?;
            rotazione = true;
            a_caso |= rot.b("Randomized");
            for p in rot.s("ProfileNames").split(';').map(str::trim).filter(|x| !x.is_empty()) {
                if !profili.iter().any(|(q, _)| q == p) {
                    profili.push((p.to_string(), 1));
                }
            }
        } else {
            let p = b.trim_end_matches(".bot").to_string();
            match profili.iter_mut().find(|(q, _)| *q == p) {
                Some((_, n)) => *n += 1,
                None => profili.push((p, 1)),
            }
        }
    }
    if profili.is_empty() {
        return Err("nessun bersaglio".into());
    }
    if rotazione && in_campo as usize > MAX_CORPI {
        return Err(format!("{in_campo} bersagli insieme (al massimo {MAX_CORPI})"));
    }
    if rotazione {
        // I .bot accanto alla rotazione ci entrano come profili, una volta sola.
        for p in profili.iter_mut() {
            p.1 = 1;
        }
    }
    if rotazione && profili.len() > MAX_PROFILI {
        note.push(format!("rotazione di {} profili: tenuti i primi {MAX_PROFILI}", profili.len()));
        profili.truncate(MAX_PROFILI);
    }
    if profili.len() > MAX_PROFILI {
        return Err(format!("{} tipi di bersaglio (al massimo {MAX_PROFILI})", profili.len()));
    }
    let totale: u32 = profili.iter().map(|p| p.1).sum();
    if !rotazione && totale as usize > MAX_CORPI {
        return Err(format!("{totale} bersagli insieme (al massimo {MAX_CORPI})"));
    }

    match sce.zone {
        (0, _) => {}
        (n, t) if t == n => {
            note.push(format!("{n} zone di comparsa: i bersagli nascono in punti fissi dentro le zone"))
        }
        (n, t) => note.push(format!("{n} zone di comparsa: tenute {t}, un punto fisso ciascuna")),
    }
    // La mappa: occhio, stanza e punti dei bersagli, in metri e nel riferimento di aimpro.
    let m = |p: DVec3| p * scala * k;
    // Il giocatore: un punto solo della squadra B, se no uno della B, se no il primo.
    let i_g = sce
        .punti
        .iter()
        .position(|p| p.b && !p.a)
        .or_else(|| sce.punti.iter().position(|p| p.b))
        .or(if sce.punti.is_empty() { None } else { Some(0) })
        .ok_or("la mappa non ha punti di comparsa")?;
    let p_g = m(sce.punti[i_g].p);
    // I bersagli: i punti della squadra A, se no tutti gli altri.
    let altri = || sce.punti.iter().enumerate().filter(|(i, _)| *i != i_g).map(|(_, p)| p);
    let bersagli: Vec<DVec3> = if altri().any(|p| p.a) {
        altri().filter(|p| p.a).map(|p| m(p.p)).collect()
    } else {
        altri().map(|p| m(p.p)).collect()
    };
    if bersagli.is_empty() {
        return Err("la mappa non ha punti per i bersagli".into());
    }
    let cam = car_g.s("CameraOffset");
    let cam_z = cam.split_whitespace().find_map(|x| x.strip_prefix("Z=")).and_then(|z| z.parse::<f64>().ok());
    // L'occhio: l'offset della camera se c'è, se no quasi in cima al corpo del giocatore (160 u se manca anche
    // quello); mai sul pavimento, dove il raggio verso il basso non troverebbe niente.
    let corpo_g = if car_g.f("MainBBHeight") > 0.0 { car_g.f("MainBBHeight") * 0.9 } else { 160.0 };
    let alto = cam_z.filter(|z| *z > 1.0).unwrap_or(corpo_g);
    let occhio = p_g + DVec3::Y * alto * k;
    // Avanti: verso il baricentro dei bersagli, in orizzontale.
    let baricentro = bersagli.iter().fold(DVec3::ZERO, |a, b| a + *b) / bersagli.len() as f64;
    let verso = DVec2::new(baricentro.x - occhio.x, baricentro.z - occhio.z);
    let avanti = if verso.length() > 0.01 { verso.normalize() } else { DVec2::new(0.0, 1.0) };
    let destra = DVec2::new(-avanti.y, avanti.x);
    let brush: Vec<(DVec3, DVec3)> = sce.brush.iter().map(|(a, b)| (m(*a), m(*b))).collect();
    let tubi: Vec<(DVec3, f64, f64)> =
        sce.tubi.iter().map(|(c, r, h)| (m(*c), r * scala * k, h * scala * k)).collect();
    // In ogni direzione la parete è il guscio della mappa: l'ultimo brush che il raggio incontra, e mai uno più vicino
    // del bersaglio più lontano. Così le gabbie trasparenti attorno al giocatore (SmoothBot) e gli ostacoli in mezzo
    // non diventano pareti.
    let oltre = |d: DVec3| bersagli.iter().map(|p| (*p - occhio).dot(d)).fold(0.0f64, f64::max) - 0.05;
    let raggio = |d: DVec3| -> Option<f64> {
        let minimo = oltre(d);
        brush
            .iter()
            .filter(|(lo, hi)| !(occhio.cmpgt(*lo + 1e-3).all() && occhio.cmplt(*hi - 1e-3).all()))
            .filter_map(|(lo, hi)| scatola(occhio, d, *lo, *hi))
            .chain(tubi.iter().filter_map(|(c, r, h)| dentro_tubo(occhio, d, *c, *r, *h)))
            .filter(|t| *t >= minimo)
            .fold(None, |a: Option<f64>, t| Some(a.map_or(t, |a| a.max(t))))
    };
    let d3 = |v: DVec2| DVec3::new(v.x, 0.0, v.y);
    let lontano = 100.0;
    let mut aperta = Vec::new();
    // Se in una direzione non c'è niente, il bordo dell'ingombro di tutta la mappa (se è oltre i bersagli).
    let (tutto_lo, tutto_hi) = brush
        .iter()
        .fold((DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)), |(a, b), (lo, hi)| {
            (a.min(*lo), b.max(*hi))
        });
    let bordo = |d: DVec3| -> Option<f64> {
        (0..3)
            .filter(|i| d[*i].abs() > 1e-9)
            .map(|i| ((if d[i] > 0.0 { tutto_hi[i] } else { tutto_lo[i] }) - occhio[i]) / d[i])
            .fold(None, |a: Option<f64>, t| Some(a.map_or(t, |a| a.min(t))))
            .filter(|t| t.is_finite() && *t >= oltre(d) && *t > 0.3)
    };
    let mut lato_di = |d: DVec3, nome: &str| {
        raggio(d).or_else(|| bordo(d)).unwrap_or_else(|| {
            aperta.push(nome.to_string());
            lontano
        })
    };
    let (dx, sx) = (lato_di(d3(destra), "destra"), lato_di(-d3(destra), "sinistra"));
    let (fr, di) = (lato_di(d3(avanti), "davanti"), lato_di(-d3(avanti), "dietro"));
    let (su, giu) = (lato_di(DVec3::Y, "sopra"), lato_di(-DVec3::Y, "sotto"));
    if !aperta.is_empty() {
        note.push(format!("mappa aperta ({}): pareti a {lontano} m", aperta.join(", ")));
    }
    let pavimento = occhio.y - giu;
    let larghezza = (dx + sx).clamp(4.0, 200.0);
    let altezza = (su + giu).clamp(3.0, 100.0);
    let occhio_su = giu.clamp(0.5, altezza - 0.5);
    let profondita = fr.clamp(3.0, 200.0);
    let dietro = di.clamp(0.3, 200.0);
    let lato = ((dx - sx) / 2.0).clamp(-(larghezza / 2.0 - 0.2), larghezza / 2.0 - 0.2);
    if sce.brush.len() > 30 {
        note.push(format!("mappa con {} brush: tenuta la scatola che si vede dall'occhio", sce.brush.len()));
    }
    // I punti dei bersagli nel riferimento di aimpro (occhio in x = 0, z = 0, pavimento a y = 0).
    let locale = |p: DVec3| {
        let o = DVec2::new(p.x - occhio.x, p.z - occhio.z);
        DVec3::new(o.dot(destra), (p.y - pavimento).max(0.0), -o.dot(avanti))
    };
    let punti: Vec<DVec3> = bersagli.iter().map(|p| locale(*p)).collect();

    // I profili dei bersagli.
    let mut testo_profili = String::new();
    let mut ha_salti = false;
    let mut si_muove = false;
    let mut massimo_vita = 0.0f64;
    for (nome_bot, quanti) in &profili {
        let bot =
            sce.sezione("Bot Profile", nome_bot).ok_or_else(|| format!("profilo {nome_bot} mancante"))?;
        if bot.b("UseWeapons") && !invincibile_giocatore {
            // Senza punti persi quando si è colpiti (controllato sopra) gli spari dei bersagli non cambiano il
            // punteggio: qui non sparano.
            note.push(format!("{nome_bot}: in KovaaK's spara al giocatore, qui no"));
        }
        let car = sce
            .sezione("Character Profile", bot.s("CharacterProfile"))
            .ok_or_else(|| format!("personaggio {} mancante", bot.s("CharacterProfile")))?;
        let nomi_schivata: Vec<&str> = bot.s("DodgeProfileNames").split(';').map(str::trim).collect();
        let pesi: Vec<f64> =
            bot.s("DodgeProfileWeights").split(';').map(|x| x.trim().parse().unwrap_or(1.0)).collect();
        // Più profili di schivata: il più pesante (aimpro ne tiene uno per corpo).
        let scelta = nomi_schivata
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.is_empty())
            .max_by(|a, b| pesi.get(a.0).unwrap_or(&1.0).total_cmp(pesi.get(b.0).unwrap_or(&1.0)))
            .map(|(_, n)| *n);
        if nomi_schivata.iter().filter(|n| !n.is_empty()).count() > 1 {
            note.push(format!("{nome_bot}: più profili di movimento, tenuto il più frequente"));
        }
        let sch = scelta.and_then(|n| sce.sezione("Dodge Profile", n));
        let forma = match car.s("MainBBType") {
            "Cuboid" => "scatola",
            "Spheroid" => "ellissoide",
            // "Cylindrical" è la capsula di Unreal: alta MainBBHeight in tutto, con le estremità tonde (ww4t e
            // ww6t: alta 100 e raggio 50, nel gioco una sfera).
            _ => "capsula",
        };
        let modello = car.s("CharacterModel");
        if !modello.is_empty() && !modello.eq_ignore_ascii_case("None") {
            note.push(format!(
                "{nome_bot}: in KovaaK's ha la figura di un personaggio ({modello}), qui la sua sagoma"
            ));
        }
        let raggio_c = (car.f("MainBBRadius") * k).clamp(0.02, 10.0);
        // Lo "Spheroid" di KovaaK's è una sfera di raggio MainBBRadius: i bersagli di VT Multiclick (Height 91,
        // Radius 14) nel gioco sono palline, non ellissoidi alti sei volte la larghezza.
        let altezza_c = if forma == "ellissoide" {
            (2.0 * raggio_c).max(0.05)
        } else if forma == "capsula" {
            // Come Unreal: la capsula non è mai più bassa del suo diametro (poggia sui piedi anche così).
            (car.f("MainBBHeight") * k).clamp(2.0 * raggio_c, 20.0_f64.max(2.0 * raggio_c))
        } else {
            (car.f("MainBBHeight") * k).clamp(0.05, 20.0)
        };
        let jetpack = car.b("HasJetpack");
        if jetpack {
            note.push(format!("{nome_bot}: vola col jetpack, qui a quota fissa"));
        }
        let gravita = if jetpack { 0.0 } else { (car.f("Gravity") * GRAVITA_U * k).clamp(0.0, 200.0) };
        // Il movimento di KovaaK's è in stile Quake (`MovementType=Base`): a terra l'attrito toglie velocità in
        // proporzione (Friction × v), quindi la velocità di regime è Acceleration / Friction se sta sotto MaxSpeed.
        // Dedotto, non misurato: SmoothBot (MaxSpeed 5000, Acceleration 6000, Friction 4) andrebbe a 25 m/s, cioè
        // 60 gradi al secondo a 24 m, invece di 7,5 m/s.
        let regime =
            if car.f("Friction") > 0.0 { car.f("Acceleration") / car.f("Friction") } else { f64::INFINITY };
        let velocita = (car.f("MaxSpeed").min(regime) * k).clamp(0.0, 100.0);
        let vita = car.f("MaxHealth").clamp(0.001, 1_000_000.0);
        massimo_vita = massimo_vita.max(vita);
        let mut p = String::new();
        let _ = writeln!(p, "\n[[profilo]]");
        let _ = writeln!(p, "# {}", stringa(nome_bot));
        let _ = writeln!(p, "numero = {quanti}");
        let _ = writeln!(p, "forma = \"{forma}\"");
        let _ = writeln!(p, "altezza = {}", n(altezza_c));
        let _ = writeln!(p, "raggio = {}", n(raggio_c));
        if car.b("MainBBHasHead") {
            let _ = writeln!(p, "testa = {}", n((car.f("MainBBHeadRadius") * k).clamp(0.0, 5.0)));
            let _ = writeln!(
                p,
                "testa_su = {}",
                n(((car.f("MainBBHeight") + car.f("MainBBHeadOffset")) * k).clamp(-20.0, 40.0))
            );
        }
        let _ = writeln!(p, "vita = {}", n(vita));
        let _ = writeln!(p, "rigenerazione = {}", n(car.f("HealthRegenPerSec").clamp(0.0, 1_000_000.0)));
        let (rmin, rmax) =
            (car.f("MinRespawnDelay").clamp(0.0, 30.0), car.f("MaxRespawnDelay").clamp(0.0, 30.0));
        let _ = writeln!(p, "ricomparsa_min_s = {}", n(rmin.min(rmax)));
        let _ = writeln!(p, "ricomparsa_max_s = {}", n(rmax.max(rmin)));
        let _ = writeln!(p, "velocita = {}", n(velocita));
        let _ = writeln!(p, "accelerazione = {}", n((car.f("Acceleration") * k).clamp(0.0, 10_000.0)));
        let _ = writeln!(p, "controllo_in_aria = {}", n(car.f("AirControl").clamp(0.0, 1.0)));
        let _ = writeln!(p, "gravita = {}", n(gravita));
        let _ = writeln!(p, "salto = {}", n((car.f("JumpVelocity") * k).clamp(0.0, 100.0)));
        let _ = writeln!(p, "rimbalzo = {}", car.b("BounceOffWalls"));
        let _ = writeln!(
            p,
            "mult_lato = {}",
            n(if car.f("StrafeSpeedMult") > 0.0 { car.f("StrafeSpeedMult").min(4.0) } else { 1.0 })
        );
        if let Some(s) = sch.filter(|_| !bot.b("NoDodging")) {
            let tempo = |a: &str, b: &str| {
                let x = s.f(a).clamp(0.05, 60.0);
                (x, s.f(b).clamp(x, 60.0))
            };
            let (lmin, lmax) = tempo("MinLRTimeChange", "MaxLRTimeChange");
            let (amin, amax) = tempo("MinFBTimeChange", "MaxFBTimeChange");
            let (smin, smax) = tempo("MinJumpTime", "MaxJumpTime");
            let pmin = s.f("StrafeSwapMinPause").clamp(0.0, 10.0);
            let pmax = s.f("StrafeSwapMaxPause").clamp(pmin, 10.0);
            let dmin = (s.f("MinTargetDistance") * k).clamp(0.0, 1000.0);
            let dmax = (s.f("MaxTargetDistance") * k).clamp(dmin, 1000.0);
            let mult = |c: &str| if s.f(c) > 0.0 { s.f(c).clamp(0.1, 10.0) } else { 1.0 };
            let salto_prob =
                if car.f("JumpVelocity") > 0.0 { s.f("JumpFrequency").clamp(0.0, 1.0) } else { 0.0 };
            ha_salti |= salto_prob > 0.0 && gravita > 0.0;
            si_muove |= velocita > 0.0 && (s.b("ToggleLeftRight") || s.b("ToggleForwardBack"));
            let _ = writeln!(p, "lato = {}", s.b("ToggleLeftRight"));
            let _ = writeln!(p, "avanti = {}", s.b("ToggleForwardBack"));
            let _ = writeln!(p, "lato_min_s = {}\nlato_max_s = {}", n(lmin), n(lmax));
            let _ = writeln!(
                p,
                "mult_sinistra = {}\nmult_destra = {}",
                n(mult("LeftStrafeTimeMult")),
                n(mult("RightStrafeTimeMult"))
            );
            let _ = writeln!(p, "avanti_min_s = {}\navanti_max_s = {}", n(amin), n(amax));
            let _ = writeln!(p, "pausa_min_s = {}\npausa_max_s = {}", n(pmin), n(pmax));
            let _ = writeln!(
                p,
                "salto_prob = {}\nsalto_min_s = {}\nsalto_max_s = {}",
                n(salto_prob),
                n(smin),
                n(smax)
            );
            let _ = writeln!(p, "distanza_min = {}\ndistanza_max = {}", n(dmin), n(dmax));
        }
        testo_profili.push_str(&p);
    }

    // Comparsa: i punti, o il parallelepipedo che li contiene se sono tanti (le pareti dense delle 1wall). Se il
    // parallelepipedo contiene il giocatore (le mappe a 360 gradi) un bersaglio potrebbe nascergli addosso: allora
    // 16 punti presi a intervalli regolari dall'elenco.
    let mut comparsa = String::from("\n[comparsa]\n");
    let (lo, hi) =
        punti.iter().fold((DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)), |(a, b), p| {
            (a.min(*p), b.max(*p))
        });
    let attorno = lo.x < 1.0 && hi.x > -1.0 && lo.z < 1.0 && hi.z > -1.0;
    if punti.len() <= MAX_PUNTI || attorno {
        let scelti: Vec<DVec3> = if punti.len() <= MAX_PUNTI {
            punti.clone()
        } else {
            note.push(format!("{} punti di comparsa attorno al giocatore: tenuti {MAX_PUNTI}", punti.len()));
            (0..MAX_PUNTI).map(|i| punti[i * punti.len() / MAX_PUNTI]).collect()
        };
        let lista: Vec<String> =
            scelti.iter().map(|p| format!("[{}, {}, {}]", n(p.x), n(p.y), n(p.z))).collect();
        let _ = writeln!(comparsa, "punti = [{}]", lista.join(", "));
    } else {
        let _ = writeln!(comparsa, "min = [{}, {}, {}]", n(lo.x), n(lo.y), n(lo.z));
        let _ = writeln!(comparsa, "max = [{}, {}, {}]", n(hi.x), n(hi.y), n(hi.z));
    }

    // Punteggio e categoria.
    let (per_uccisione, per_danno, per_secondo) =
        (t.f("ScorePerKill"), t.f("ScorePerDamage"), t.f("ScorePerTime"));
    let (per_colpo, per_errore) = (t.f("ScorePerHit").max(0.0), t.f("ScoreLossPerMiss").max(0.0));
    for (campo, cosa) in [
        ("ScoreMultDamageEfficiency", "efficienza del danno"),
        ("ScoreMultKillEfficiency", "efficienza delle uccisioni"),
    ] {
        if t.b(campo) {
            note.push(format!(
                "punteggio moltiplicato per l'{cosa}: qui no, i punti vengono diversi da KovaaK's"
            ));
        }
    }
    if per_uccisione <= 0.0 && per_danno <= 0.0 && per_secondo <= 0.0 && per_colpo <= 0.0 {
        return Err("nessun punteggio che aimpro sappia contare".into());
    }
    let invincibili = t.b("InvincibleBots");
    let tracking =
        per_secondo > 0.0 || invincibili || (automatica && per_danno > 0.0 && per_uccisione <= 0.0);
    let categoria = if tracking {
        if ha_salti || bersagli.iter().any(|p| (p.y - pavimento) > 1.0) {
            "reactive-tracking"
        } else {
            "smooth-tracking"
        }
    } else if (if rotazione { in_campo } else { totale }) > 1
        && massimo_vita > arma.f("DamagePerShot").max(1.0) * 1.5
    {
        "target-switching"
    } else if si_muove {
        "dynamic-clicking"
    } else {
        "static-clicking"
    };
    let difficolta = match t.f("DifficultyTag") as i64 {
        ..=1 => "facile",
        2 | 3 => "media",
        4 => "difficile",
        _ => "estrema",
    };
    if t.f("TimeRefilledByKill") > 0.0 {
        note.push("tempo che si ricarica con le uccisioni: qui la durata è fissa".into());
    }

    let descrizione: String = t.s("Description").chars().take(400).collect();
    let autore = t.s("AuthorsTag");
    let fonte: String =
        format!("KovaaK's: {nome}{}", if autore.is_empty() { String::new() } else { format!(" ({autore})") })
            .chars()
            .take(200)
            .collect();
    // Un nome senza lettere né cifre (simboli, o tutto in un altro alfabeto) dà l'id dal nome del file, e se
    // neanche quello basta da un'impronta del nome: due file così non diventano "doppioni".
    let mut id = id_da(&nome);
    if id == "k" {
        id = id_da(nome_file.trim_end_matches(".sce"));
    }
    if id == "k" {
        let impronta = nome
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        id = format!("k-{impronta:016x}");
    }
    let mut s = String::new();
    let _ = writeln!(s, "# Convertito da KovaaK's con aimpro --converti.");
    let _ = writeln!(s, "formato = 2\nmotore = \"kovaaks\"");
    let _ = writeln!(s, "id = {}", stringa(&id));
    let _ = writeln!(s, "nome = {}", stringa(&nome));
    let _ = writeln!(s, "descrizione = {}", stringa(&descrizione));
    let _ = writeln!(s, "fonte = {}", stringa(&fonte));
    let _ = writeln!(s, "categoria = \"{categoria}\"");
    let _ = writeln!(s, "difficolta = \"{difficolta}\"");
    let _ = writeln!(s, "durata_s = {}", n(t.f("Timelimit").clamp(5.0, 300.0)));
    let _ = writeln!(s, "\n[stanza]");
    let _ = writeln!(
        s,
        "larghezza = {}\naltezza = {}\nprofondita = {}\ndietro = {}\nocchio = {}\nlato = {}",
        n(larghezza),
        n(altezza),
        n(profondita),
        n(dietro),
        n(occhio_su),
        n(lato)
    );
    let colpi_per_clic = (arma.f("ShotsPerClick") as u32).clamp(1, 20);
    let munizioni = (arma.f("AmmoPerShot") as u32).max(1);
    let caricatore = (arma.f("MagazineMax") as u32 / munizioni).min(10_000);
    let _ = writeln!(s, "\n[arma]");
    let _ = writeln!(s, "danno = {}", n(arma.f("DamagePerShot").clamp(0.0, 100_000.0)));
    let _ = writeln!(s, "intervallo_s = {}", n(arma.f("TimeBetweenShots").clamp(0.005, 10.0)));
    let _ = writeln!(s, "automatica = {automatica}");
    let _ = writeln!(s, "colpi_per_clic = {colpi_per_clic}");
    let _ = writeln!(s, "caricatore = {caricatore}");
    let _ = writeln!(s, "ricarica_s = {}", n(arma.f("ReloadTimeFromEmpty").clamp(0.0, 10.0)));
    let _ = writeln!(s, "margine = {}", n((arma.f("HitscanRadius") * k).clamp(0.0, 2.0)));
    let _ = writeln!(s, "\n[punti]");
    let _ = writeln!(
        s,
        "per_uccisione = {}\nper_danno = {}\nper_secondo = {}",
        n(per_uccisione.max(0.0)),
        n(per_danno.max(0.0)),
        n(per_secondo.max(0.0))
    );
    let _ = writeln!(
        s,
        "per_colpo = {}\nper_errore = {}",
        n(per_colpo.min(100_000.0)),
        n(per_errore.min(100_000.0))
    );
    let _ = writeln!(s, "per_precisione = {}", t.b("ScoreMultAccuracy"));
    let _ = writeln!(s, "\n[giro]");
    let _ = writeln!(
        s,
        "rotazione = {rotazione}\nvite = {}\ninvincibili = {invincibili}",
        (t.f("BotMaxLives").max(0.0) as u32).min(100_000)
    );
    if rotazione {
        let _ = writeln!(
            s,
            "in_campo = {in_campo}
a_caso = {a_caso}"
        );
    }
    let tempo = if t.f("Timescale") > 0.0 { t.f("Timescale").clamp(0.1, 4.0) } else { 1.0 };
    let _ = writeln!(s, "tempo = {}", n(tempo));
    s.push_str(&comparsa);
    s.push_str(&testo_profili);

    // Il file deve leggersi come gli altri: se no, è un errore del convertitore, e si dice.
    crate::scenari::leggi(&s).map_err(|e| format!("convertito ma non valido: {e}"))?;
    Ok(Convertito { id, nome, testo: s, note })
}

/// Il raggio `o + t d` contro la scatola: il primo t > 0 in cui entra.
fn scatola(o: DVec3, d: DVec3, lo: DVec3, hi: DVec3) -> Option<f64> {
    let (mut a, mut b) = (f64::NEG_INFINITY, f64::INFINITY);
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            // Un millimetro di tolleranza: il giocatore sta spesso proprio sul bordo di un brush.
            if o[i] < lo[i] - 1e-3 || o[i] > hi[i] + 1e-3 {
                return None;
            }
        } else {
            let (t1, t2) = ((lo[i] - o[i]) / d[i], (hi[i] - o[i]) / d[i]);
            a = a.max(t1.min(t2));
            b = b.min(t1.max(t2));
        }
    }
    (a <= b && a > 0.0).then_some(a)
}

/// Da dentro il tubo (base centrata in `c`, raggio `r`, altezza `h`): dove il raggio `o + t d` esce dalla parete o
/// dalle basi. `None` se `o` non è dentro.
fn dentro_tubo(o: DVec3, d: DVec3, c: DVec3, r: f64, h: f64) -> Option<f64> {
    let q = o - c;
    if q.x * q.x + q.z * q.z > r * r || q.y < 0.0 || q.y > h {
        return None;
    }
    let mut t = f64::INFINITY;
    let a = d.x * d.x + d.z * d.z;
    if a > 1e-12 {
        let b = q.x * d.x + q.z * d.z;
        let cc = q.x * q.x + q.z * q.z - r * r;
        t = (-b + (b * b - a * cc).max(0.0).sqrt()) / a;
    }
    if d.y > 1e-12 {
        t = t.min((h - q.y) / d.y);
    } else if d.y < -1e-12 {
        t = t.min(-q.y / d.y);
    }
    t.is_finite().then_some(t)
}

/// Converte tutti i .sce di `da` in `a`; scrive `rapporto.md` e dice quanti ne ha convertiti e saltati.
pub fn converti_cartella(da: &Path, a: &Path) -> std::io::Result<(usize, usize)> {
    std::fs::create_dir_all(a)?;
    let mut file: Vec<_> = std::fs::read_dir(da)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sce")))
        .collect();
    file.sort();
    let (mut fatti, mut saltati) = (Vec::new(), Vec::new());
    let mut visti = std::collections::HashSet::new();
    for p in &file {
        let nome_file = p.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let letto = match std::fs::read(p) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                saltati.push((nome_file, format!("non si legge: {e}")));
                continue;
            }
        };
        match converti(&letto, &nome_file) {
            Ok(c) if visti.insert(c.id.clone()) => {
                std::fs::write(a.join(format!("{}.toml", c.id)), &c.testo)?;
                fatti.push((nome_file, c));
            }
            Ok(c) => saltati.push((nome_file, format!("doppione di {}", c.id))),
            Err(e) => saltati.push((nome_file, e)),
        }
    }
    let mut r = format!(
        "# Conversione da KovaaK's\n\nConvertiti {} su {}, saltati {}.\n\n## Saltati\n\n| file | motivo |\n|---|---|\n",
        fatti.len(),
        file.len(),
        saltati.len()
    );
    for (f, m) in &saltati {
        let _ = writeln!(r, "| {f} | {m} |");
    }
    r.push_str("\n## Convertiti con approssimazioni\n\n| file | id | note |\n|---|---|---|\n");
    for (f, c) in fatti.iter().filter(|(_, c)| !c.note.is_empty()) {
        let _ = writeln!(r, "| {f} ({}) | {} | {} |", c.nome, c.id, c.note.join("; "));
    }
    std::fs::write(a.join("rapporto.md"), r)?;
    Ok((fatti.len(), saltati.len()))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn l_id_viene_dal_nome() {
        assert_eq!(id_da("VT DotTS Intermediate S5"), "k-vt-dotts-intermediate-s5");
        assert_eq!(id_da("1wall 6targets small"), "k-1wall-6targets-small");
        assert_eq!(id_da("Popcorn (Goated) %!"), "k-popcorn-goated");
    }

    /// Un .sce minimo scritto per il test (non un file di KovaaK's): una stanza di 2000 × 600 × 2000 u, il
    /// giocatore in fondo e un bersaglio a 1000 u davanti, mappa a scala 1.
    fn sce_di_prova(arma: &[&str]) -> String {
        let mut righe: Vec<String> = [
            "Name=Prova Uno",
            "PlayerCharacters=Giocatore",
            "AddedBots=Bersaglio.bot;Bersaglio.bot",
            "MapScale=1.0",
            "Timelimit=60.0",
            "ScorePerKill=1.0",
            "ScoreMultAccuracy=true",
            "DifficultyTag=2",
            "",
            "[Bot Profile]",
            "Name=Bersaglio",
            "CharacterProfile=Corpo",
            "DodgeProfileNames=Schiva",
            "DodgeProfileWeights=1.0",
            "",
            "[Character Profile]",
            "Name=Giocatore",
            "WeaponProfileNames=Pistola;;",
            "MainBBHeight=200.0",
            "CameraOffset=X=0.000 Y=0.000 Z=160.000",
            "",
            "[Character Profile]",
            "Name=Corpo",
            "MaxHealth=100.0",
            "MaxSpeed=600.0",
            "Acceleration=4000.0",
            "Gravity=1.0",
            "JumpVelocity=0.0",
            "MainBBType=Spheroid",
            "MainBBHeight=100.0",
            "MainBBRadius=50.0",
            "",
            "[Dodge Profile]",
            "Name=Schiva",
            "ToggleLeftRight=true",
            "MinLRTimeChange=0.5",
            "MaxLRTimeChange=1.0",
            "MinTargetDistance=400.0",
            "MaxTargetDistance=1600.0",
            "",
        ]
        .iter()
        .chain(arma)
        .map(|r| r.to_string())
        .collect();
        righe.push("[Map Data]".into());
        let scatole = [
            ([-1000, -16, -1000], [1000, 0, 1000]),
            ([-1000, 600, -1000], [1000, 616, 1000]),
            ([-1016, 0, -1000], [-1000, 600, 1000]),
            ([1000, 0, -1000], [1016, 600, 1000]),
            ([-1000, 0, -1016], [1000, 600, -1000]),
            ([-1000, 0, 1000], [1000, 600, 1016]),
        ];
        for (lo, hi) in scatole {
            righe.push("\tbrush".into());
            righe.push("\t\tvertices".into());
            righe.push(format!("\t\t\t{} {} {}", lo[0], lo[1], lo[2]));
            righe.push(format!("\t\t\t{} {} {}", hi[0], hi[1], hi[2]));
        }
        for (z, squadra) in [(-800, "teamB"), (200, "teamA")] {
            righe.push("\tentity".into());
            righe.push("\t\ttype PlayerSpawn".into());
            righe.push(format!("\t\tVector3 position 0 0 {z}"));
            righe.push(format!("\t\tBool8 {squadra} 0"));
        }
        righe.join("\n")
    }

    #[test]
    fn le_zone_di_comparsa_diventano_punti_dentro_le_zone() {
        // Due zone come quelle di VT domiClick: 64 × 152 u, una dritta e una ruotata di 90 gradi attorno al suo
        // angolo; più il punto del giocatore.
        let json = r#"{"objects": [
            {"type": "gameObject", "name": "SpawnVolume", "location": "0, 0, 0", "rotation": "0, 0, 0",
             "scale": "0.64, 1.52, 0.96", "properties": [{"name": "TeamMask", "value": 2}]},
            {"type": "gameObject", "name": "SpawnVolume", "location": "1000, 0, 0", "rotation": "0, 0, 90",
             "scale": "0.64, 1.52, 0.96", "properties": [{"name": "TeamMask", "value": 2}]},
            {"type": "gameObject", "name": "SpawnPoint", "location": "0, -500, 0", "rotation": "0, 0, 0",
             "scale": "1, 1, 1", "properties": [{"name": "TeamMask", "value": 1}]}
        ]}"#;
        let mut sce = Sce::default();
        sce.leggi_json(json);
        assert_eq!(sce.zone, (2, 2));
        let bersagli: Vec<DVec3> = sce.punti.iter().filter(|p| p.a).map(|p| p.p).collect();
        assert_eq!(bersagli.len(), MAX_PUNTI, "{} per zona", MAX_PUNTI / 2);
        assert_eq!(sce.punti.iter().filter(|p| p.b).count(), 1);
        // La zona dritta: x a metà (32), y lungo i 152 u, z (qui y, in alto) a metà (48).
        for p in &bersagli[..MAX_PUNTI / 2] {
            assert!((p.x - 32.0).abs() < 1e-6 && (p.y - 48.0).abs() < 1e-6, "{p}");
            assert!(p.z > 0.0 && p.z < 152.0, "{p}");
        }
        // Quella ruotata di 90 gradi attorno all'angolo (1000, 0): il lato lungo va verso x negativo.
        for p in &bersagli[MAX_PUNTI / 2..] {
            assert!(p.x < 1000.0 && p.x > 1000.0 - 152.0, "{p}");
            assert!((p.z - 32.0).abs() < 1e-6, "{p}");
        }
    }

    #[test]
    fn con_tante_zone_i_punti_restano_al_massimo_sedici() {
        let zona = |x: i32, maschera: u32| {
            format!(
                r#"{{"type": "gameObject", "name": "SpawnVolume", "location": "{x}, 0, 0", "rotation": "0, 0, 0",
                "scale": "1, 1, 1", "properties": [{{"name": "TeamMask", "value": {maschera}}}]}}"#
            )
        };
        let mut oggetti: Vec<String> = (0..20).map(|i| zona(i * 200, 2)).collect();
        oggetti.push(zona(-500, 1));
        oggetti.push(
            r#"{"type": "gameObject", "name": "SpawnPoint", "location": "0, 900, 0", "rotation": "0, 0, 0",
            "scale": "1, 1, 1", "properties": [{"name": "TeamMask", "value": 2}]}"#
                .into(),
        );
        let mut sce = Sce::default();
        sce.leggi_json(&format!(r#"{{"objects": [{}]}}"#, oggetti.join(",")));
        assert_eq!(sce.punti.iter().filter(|p| p.a).count(), MAX_PUNTI);
        assert_eq!(sce.zone, (20, MAX_PUNTI - 1), "un posto lo tiene il punto dei bersagli");
        // La zona del giocatore dà un punto solo, il suo centro, e non toglie posti ai bersagli.
        let giocatore: Vec<_> = sce.punti.iter().filter(|p| p.b && !p.a).collect();
        assert_eq!(giocatore.len(), 1);
        assert!((giocatore[0].p.x + 450.0).abs() < 1e-6);
    }

    #[test]
    fn un_sce_semplice_diventa_uno_scenario() {
        let arma = [
            "[Weapon Profile]",
            "Name=Pistola",
            "Type=Hitscan",
            "Category=SemiAuto",
            "DamagePerShot=100.0",
            "TimeBetweenShots=0.1",
            "ShotsPerClick=1",
            "MagazineMax=0",
        ];
        let c = converti(&sce_di_prova(&arma), "prova.sce").unwrap();
        assert_eq!(c.id, "k-prova-uno");
        let s = crate::scenari::leggi(&c.testo).unwrap();
        let k = s.regole.kovaaks.unwrap();
        assert_eq!((k.n_profili, k.n_corpi), (1, 2));
        // 2000 u × 0,005 = 10 m di lato; l'occhio a 160 u = 0,8 m; davanti 1800 u = 9 m, dietro 200 u = 1 m.
        let st = s.regole.stanza;
        assert!((st.larghezza - 10.0).abs() < 1e-6, "{st:?}");
        assert!((st.altezza - 3.0).abs() < 1e-6 && (st.occhio - 0.8).abs() < 1e-6, "{st:?}");
        assert!((st.profondita - 9.0).abs() < 1e-6 && (st.dietro - 1.0).abs() < 1e-6, "{st:?}");
        assert!(c.testo.contains("punti = [[0.0, 0.0, -5.0]]"), "{}", c.testo);
        assert!(
            c.testo.contains("forma = \"ellissoide\"") && c.testo.contains("velocita = 3.0"),
            "{}",
            c.testo
        );
    }

    #[test]
    fn un_nome_senza_lettere_prende_l_id_dal_file_o_da_un_impronta() {
        let arma = ["[Weapon Profile]", "Name=Pistola", "Type=Hitscan", "DamagePerShot=100.0"];
        let testo = sce_di_prova(&arma).replace("Name=Prova Uno", "Name=-----");
        assert_eq!(converti(&testo, "Mio File.sce").unwrap().id, "k-mio-file");
        let id = converti(&testo, "----.sce").unwrap().id;
        assert!(id.starts_with("k-") && id.len() == 18, "{id}");
    }

    #[test]
    fn un_arma_a_proiettili_si_salta_col_motivo() {
        let arma = [
            "[Weapon Profile]",
            "Name=Pistola",
            "Type=Projectile",
            "Category=SemiAuto",
            "DamagePerShot=100.0",
        ];
        assert_eq!(
            converti(&sce_di_prova(&arma), "prova.sce").err().unwrap(),
            "arma a proiettili (Projectile)"
        );
    }

    #[test]
    fn la_scatola_si_trova_davanti() {
        let o = DVec3::ZERO;
        let t = scatola(o, DVec3::X, DVec3::new(5.0, -1.0, -1.0), DVec3::new(6.0, 1.0, 1.0));
        assert_eq!(t, Some(5.0));
        assert_eq!(scatola(o, -DVec3::X, DVec3::new(5.0, -1.0, -1.0), DVec3::new(6.0, 1.0, 1.0)), None);
    }
}
