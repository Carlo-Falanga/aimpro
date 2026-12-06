//! I suoni del giro (sparo, raffica, colpo, errore, comparsa): originali, sintetizzati qui all'avvio (niente file né suoni di altri), e
//! riprodotti da un thread audio tutto suo con WASAPI in modalità condivisa.
//!
//! Il frame del giro non aspetta niente: `suona` incrementa un contatore atomico e, solo se il thread audio dorme,
//! lo sveglia con un `SetEvent`. Niente allocazioni, lock o chiamate a WASAPI nel frame.
//!
//! Il thread audio dorme sull'evento finché non arriva una richiesta; allora apre WASAPI sull'uscita predefinita del
//! momento, tiene in coda un periodo del motore audio (di solito 10 ms) e lo ricarica a ogni evento di WASAPI; dopo
//! 3 secondi di silenzio chiude il flusso e torna a dormire. Fuori dal giro quindi non consuma niente, e un'uscita
//! cambiata o staccata si prende alla riapertura. Il formato è il nostro (48 kHz, stereo, float) e Windows lo
//! converte in quello del dispositivo (`AUTOCONVERTPCM`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, Ordering};

/// Quando suona qualcosa nel giro. Ogni evento suona il timbro scelto nelle impostazioni (o niente): qualunque
/// timbro va bene per qualunque evento (Carlo, 06/12/2026: "non devono essere per forza riconducibili ad armi").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suono {
    /// Un clic negli scenari a clic.
    Sparo = 0,
    /// Un colpo della raffica nel tracking (tasto tenuto giù).
    Raffica = 1,
    /// Un bersaglio colpito (nel tracking, un colpo della raffica finito sulla sfera).
    Colpo = 2,
    /// Un clic a vuoto.
    Errore = 3,
    /// Una sfera che compare.
    Comparsa = 4,
}

pub const EVENTI: usize = 5;

impl Suono {
    pub const TUTTI: [Suono; EVENTI] =
        [Suono::Sparo, Suono::Raffica, Suono::Colpo, Suono::Errore, Suono::Comparsa];
}

/// Il catalogo dei timbri, tutti originali e sintetizzati qui, morbidi (seni puri, attacco di qualche
/// millisecondo, un passa basso su tutto) e alla stessa intensità percepita. I nomi sono in inglese, come nel menu.
pub const TIMBRI: [&str; 36] = [
    "Blip",
    "Blip Low",
    "Blip High",
    "Boop",
    "Beep",
    "Pop",
    "Bubble",
    "Drop",
    "Tick",
    "Tock",
    "Tap",
    "Knock",
    "Wood",
    "Click Soft",
    "Snap",
    "Pluck",
    "Pluck Low",
    "Marimba",
    "Kalimba",
    "Bell",
    "Bell Soft",
    "Ding",
    "Chime",
    "Glass",
    "Coin",
    "Sparkle",
    "Ping",
    "Sonar",
    "Laser Soft",
    "Pew",
    "Zap",
    "Chirp",
    "Whoosh",
    "Puff",
    "Thump",
    "Thud",
];

pub const FREQUENZA: u32 = 48_000;
const CANALI: usize = 2;
/// Voci che suonano insieme al massimo: oltre, la più vecchia lascia il posto.
const VOCI: usize = 16;
/// Nessun timbro scelto per un evento.
const SPENTO: u8 = u8::MAX;

/// Il nome che vuol dire "nessun suono".
pub const NESSUNO: &str = "Off";

/// L'indice nel catalogo del timbro `nome` (senza badare alle maiuscole).
pub fn indice(nome: &str) -> Option<usize> {
    TIMBRI.iter().position(|n| n.eq_ignore_ascii_case(nome))
}

// ---------------------------------------------------------------- sintesi

/// Un tono puro: frequenza che scivola da `f0` a `f1` sulla durata, che parte dopo `ritardo` secondi.
#[derive(Clone, Copy)]
struct Tono {
    f0: f64,
    f1: f64,
    ritardo: f64,
    attacco: f64,
    decadimento: f64,
    ampiezza: f64,
}

/// Un soffio di rumore bianco, ammorbidito da un passa basso (verso 0 più cupo).
#[derive(Clone, Copy)]
struct Rumore {
    ampiezza: f64,
    attacco: f64,
    decadimento: f64,
    passa_basso: f64,
}

const fn t(f0: f64, f1: f64, decadimento: f64, ampiezza: f64) -> Tono {
    Tono { f0, f1, ritardo: 0.0, attacco: 0.002, decadimento, ampiezza }
}

const fn dopo(ritardo: f64, x: Tono) -> Tono {
    Tono { ritardo, ..x }
}

const fn r(ampiezza: f64, decadimento: f64, passa_basso: f64) -> Rumore {
    Rumore { ampiezza, attacco: 0.001, decadimento, passa_basso }
}

/// Durata, toni e rumore di ogni timbro del catalogo.
fn ricetta(i: usize) -> (f64, Vec<Tono>, Option<Rumore>) {
    match TIMBRI[i] {
        "Blip" => (0.07, vec![t(880.0, 1180.0, 0.025, 1.0)], None),
        "Blip Low" => (0.08, vec![t(440.0, 560.0, 0.03, 1.0)], None),
        "Blip High" => (0.06, vec![t(1600.0, 2000.0, 0.02, 1.0)], None),
        "Boop" => (0.1, vec![t(520.0, 380.0, 0.04, 1.0)], None),
        "Beep" => (0.09, vec![Tono { attacco: 0.004, ..t(1000.0, 1000.0, 0.06, 1.0) }], None),
        "Pop" => (0.06, vec![t(300.0, 900.0, 0.015, 1.0)], None),
        "Bubble" => (0.12, vec![t(400.0, 1100.0, 0.04, 1.0)], None),
        "Drop" => (0.1, vec![t(900.0, 1600.0, 0.03, 1.0), t(1800.0, 3200.0, 0.015, 0.2)], None),
        "Tick" => (0.04, vec![t(2400.0, 2400.0, 0.006, 1.0)], None),
        "Tock" => (0.06, vec![t(900.0, 800.0, 0.012, 1.0), t(2600.0, 2600.0, 0.006, 0.3)], None),
        "Tap" => (0.035, vec![t(1200.0, 1100.0, 0.006, 0.5)], Some(r(0.5, 0.006, 0.35))),
        "Knock" => (0.08, vec![t(220.0, 180.0, 0.02, 1.0), t(540.0, 520.0, 0.012, 0.4)], None),
        "Wood" => (0.09, vec![t(700.0, 690.0, 0.025, 1.0), t(1900.0, 1880.0, 0.012, 0.35)], None),
        "Click Soft" => (0.03, vec![], Some(r(1.0, 0.003, 0.5))),
        "Snap" => (0.04, vec![t(1800.0, 1800.0, 0.004, 0.3)], Some(r(0.7, 0.004, 0.7))),
        "Pluck" => (
            0.25,
            vec![t(660.0, 655.0, 0.08, 1.0), t(1320.0, 1310.0, 0.04, 0.3), t(1980.0, 1970.0, 0.02, 0.15)],
            None,
        ),
        "Pluck Low" => (0.3, vec![t(330.0, 328.0, 0.1, 1.0), t(660.0, 656.0, 0.05, 0.35)], None),
        "Marimba" => (0.35, vec![t(523.0, 523.0, 0.12, 1.0), t(2092.0, 2092.0, 0.03, 0.35)], None),
        "Kalimba" => (0.4, vec![t(784.0, 784.0, 0.15, 1.0), t(4630.0, 4630.0, 0.02, 0.25)], None),
        "Bell" => (
            0.6,
            vec![t(1046.0, 1046.0, 0.25, 1.0), t(2887.0, 2887.0, 0.12, 0.4), t(5650.0, 5650.0, 0.06, 0.2)],
            None,
        ),
        "Bell Soft" => (0.5, vec![t(660.0, 660.0, 0.2, 1.0), t(1822.0, 1822.0, 0.1, 0.3)], None),
        "Ding" => (0.4, vec![t(1320.0, 1320.0, 0.15, 1.0), t(2640.0, 2640.0, 0.07, 0.25)], None),
        "Chime" => (0.5, vec![t(880.0, 880.0, 0.18, 1.0), dopo(0.06, t(1320.0, 1320.0, 0.16, 0.8))], None),
        "Glass" => (0.35, vec![t(2200.0, 2200.0, 0.12, 1.0), t(5300.0, 5300.0, 0.05, 0.3)], None),
        "Coin" => (0.3, vec![t(988.0, 988.0, 0.05, 1.0), dopo(0.07, t(1319.0, 1319.0, 0.15, 1.0))], None),
        "Sparkle" => (
            0.25,
            vec![
                t(2600.0, 2600.0, 0.04, 1.0),
                dopo(0.04, t(3300.0, 3300.0, 0.05, 0.7)),
                dopo(0.08, t(4000.0, 4000.0, 0.05, 0.5)),
            ],
            None,
        ),
        "Ping" => (0.3, vec![t(1760.0, 1760.0, 0.1, 1.0)], None),
        "Sonar" => (0.5, vec![Tono { attacco: 0.006, ..t(1200.0, 1150.0, 0.2, 1.0) }], None),
        "Laser Soft" => (0.12, vec![t(1800.0, 600.0, 0.05, 0.7)], None),
        "Pew" => (0.1, vec![t(1400.0, 350.0, 0.035, 1.0)], None),
        "Zap" => (0.08, vec![t(900.0, 2400.0, 0.03, 0.7)], None),
        "Chirp" => (0.06, vec![t(2000.0, 3200.0, 0.02, 1.0)], None),
        "Whoosh" => (0.2, vec![], Some(Rumore { attacco: 0.03, ..r(1.0, 0.06, 0.06) })),
        "Puff" => (0.08, vec![], Some(r(1.0, 0.02, 0.15))),
        "Thump" => (0.12, vec![t(160.0, 110.0, 0.04, 1.0)], None),
        "Thud" => (0.12, vec![t(120.0, 80.0, 0.05, 1.0)], Some(r(0.3, 0.01, 0.1))),
        n => unreachable!("timbro senza ricetta: {n}"),
    }
}

/// Il timbro `i` del catalogo come campioni mono a `frequenza`, con l'inizio e la fine a zero (niente clic). Tutti
/// i timbri escono alla stessa intensità (valore efficace dei primi 60 ms), con il picco al più a 0,6: lontani dal
/// pieno, perché a volume alto non stanchino l'orecchio. Il rumore viene da un generatore fisso: lo stesso timbro
/// suona sempre uguale.
pub fn genera(i: usize, frequenza: u32) -> Vec<f32> {
    let (durata, toni, rumore) = ricetta(i);
    let fr = f64::from(frequenza);
    let n = (durata * fr) as usize;
    let dissolvenza = (0.005 * fr) as usize;
    let mut fasi = vec![0.0f64; toni.len()];
    let mut seme = 0x2545_f491_4f6c_dd1du64;
    let mut filtrato = 0.0f64;
    // Un passa basso a circa 7 kHz su tutto: toglie gli spigoli.
    let morbido = 1.0 - (-std::f64::consts::TAU * 7000.0 / fr).exp();
    let mut uscita_morbida = 0.0f64;
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let tempo = k as f64 / fr;
        let mut v = 0.0;
        for (x, fase) in toni.iter().zip(fasi.iter_mut()) {
            let tt = tempo - x.ritardo;
            if tt < 0.0 {
                continue;
            }
            let f = x.f0 + (x.f1 - x.f0) * (tempo / durata);
            *fase += std::f64::consts::TAU * f / fr;
            let inviluppo = (1.0 - (-tt / x.attacco).exp()) * (-tt / x.decadimento).exp();
            v += x.ampiezza * inviluppo * fase.sin();
        }
        if let Some(r) = rumore {
            seme ^= seme << 13;
            seme ^= seme >> 7;
            seme ^= seme << 17;
            let bianco = (seme >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
            filtrato += r.passa_basso * (bianco - filtrato);
            let inviluppo = (1.0 - (-tempo / r.attacco).exp()) * (-tempo / r.decadimento).exp();
            v += r.ampiezza * inviluppo * filtrato / r.passa_basso.sqrt().max(0.2);
        }
        uscita_morbida += morbido * (v - uscita_morbida);
        let coda = if k + dissolvenza >= n { (n - k) as f64 / dissolvenza as f64 } else { 1.0 };
        out.push(uscita_morbida * coda);
    }
    let finestra = out.len().min((0.06 * fr) as usize).max(1);
    let efficace = (out[..finestra].iter().map(|v| v * v).sum::<f64>() / finestra as f64).sqrt();
    let picco = out.iter().fold(0f64, |m, v| m.max(v.abs()));
    let scala = if efficace > 0.0 { (0.16 / efficace).min(0.6 / picco.max(1e-9)) } else { 0.0 };
    out.into_iter().map(|v| (v * scala) as f32).collect()
}

/// Il guadagno per un volume da 0 a 100: al quadrato, come lo sente l'orecchio.
pub fn guadagno(volume: f64) -> f32 {
    let v = (volume.clamp(0.0, 100.0) / 100.0) as f32;
    v * v
}

/// Una voce che suona: quale suono e dove è arrivata.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voce {
    pub suono: usize,
    pub pos: usize,
    pub attiva: bool,
}

/// Mescola le voci attive in `uscita` (stereo interlacciato), con il guadagno, tagliando a ±1. Le voci finite si
/// spengono. Dice se resta qualcosa da suonare.
pub fn mescola(voci: &mut [Voce], campioni: &[Vec<f32>], guadagno: f32, uscita: &mut [f32]) -> bool {
    uscita.fill(0.0);
    let frame = uscita.len() / CANALI;
    for v in voci.iter_mut().filter(|v| v.attiva) {
        let c = &campioni[v.suono];
        let quanti = frame.min(c.len().saturating_sub(v.pos));
        for i in 0..quanti {
            let s = c[v.pos + i] * guadagno;
            uscita[i * CANALI] += s;
            uscita[i * CANALI + 1] += s;
        }
        v.pos += quanti;
        if v.pos >= c.len() {
            v.attiva = false;
        }
    }
    for s in uscita.iter_mut() {
        *s = s.clamp(-1.0, 1.0);
    }
    voci.iter().any(|v| v.attiva)
}

/// Aggiunge una voce; se sono tutte occupate prende il posto di quella più avanti (la più vecchia).
pub fn aggiungi(voci: &mut [Voce], suono: usize) {
    let i = voci
        .iter()
        .position(|v| !v.attiva)
        .unwrap_or_else(|| voci.iter().enumerate().max_by_key(|(_, v)| v.pos).map_or(0, |(i, _)| i));
    voci[i] = Voce { suono, pos: 0, attiva: true };
}

// ---------------------------------------------------------------- il thread

/// Quello che il frame e il menu vedono del thread audio.
pub struct Suoni {
    /// Le richieste per timbro del catalogo.
    richieste: [AtomicU32; TIMBRI.len()],
    /// Per ogni evento, l'indice del timbro scelto (`SPENTO` = niente).
    scelta: [AtomicU8; EVENTI],
    /// Il volume (0-100) in bit di f32; 0 o `acceso` falso = niente richieste.
    volume: AtomicU32,
    acceso: AtomicBool,
    /// Il thread dorme sull'evento: va svegliato.
    dorme: AtomicBool,
    sveglia: AtomicIsize,
    /// Il flusso WASAPI è partito almeno una volta (per il banco).
    pub suonati: AtomicU32,
    /// WASAPI non è partito: il motivo resta nel registro, il gioco va avanti muto.
    pub guasto: AtomicBool,
}

impl Suoni {
    /// Senza thread né dispositivo (per i test e se l'audio non parte).
    pub fn muti() -> Arc<Self> {
        Arc::new(Suoni {
            richieste: std::array::from_fn(|_| AtomicU32::new(0)),
            scelta: std::array::from_fn(|_| AtomicU8::new(SPENTO)),
            volume: AtomicU32::new(0f32.to_bits()),
            acceso: AtomicBool::new(false),
            dorme: AtomicBool::new(false),
            sveglia: AtomicIsize::new(0),
            suonati: AtomicU32::new(0),
            guasto: AtomicBool::new(false),
        })
    }

    pub fn avvia(acceso: bool, volume: f64, scelta: &[&str; EVENTI]) -> Arc<Self> {
        let s = Suoni::muti();
        s.imposta(acceso, volume);
        s.scegli(scelta);
        // Il thread parte subito ma dorme: WASAPI si apre alla prima richiesta.
        let evento = unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, None) };
        match evento {
            Ok(e) => s.sveglia.store(e.0 as isize, Ordering::Release),
            Err(e) => {
                log::warn!("suoni: evento non creato: {e}");
                s.guasto.store(true, Ordering::Release);
                return s;
            }
        }
        let t = s.clone();
        let partito = std::thread::Builder::new().name("aimpro-suoni".into()).spawn(move || {
            wasapi::gira(&t);
        });
        if partito.is_err() {
            s.guasto.store(true, Ordering::Release);
        }
        s
    }

    pub fn imposta(&self, acceso: bool, volume: f64) {
        self.volume.store((volume as f32).to_bits(), Ordering::Release);
        self.acceso.store(acceso && volume > 0.0, Ordering::Release);
    }

    /// I timbri scelti, uno per evento nell'ordine di `Suono::TUTTI` (un nome che non c'è, o "Off", è niente).
    pub fn scegli(&self, nomi: &[&str; EVENTI]) {
        for (e, nome) in Suono::TUTTI.iter().zip(nomi) {
            let i = indice(nome).map_or(SPENTO, |i| i as u8);
            self.scelta[*e as usize].store(i, Ordering::Release);
        }
    }

    fn volume(&self) -> f64 {
        f64::from(f32::from_bits(self.volume.load(Ordering::Acquire)))
    }

    /// Dal frame: niente attese, niente allocazioni.
    #[inline]
    pub fn suona(&self, s: Suono) {
        let i = self.scelta[s as usize].load(Ordering::Relaxed);
        if i != SPENTO {
            self.suona_timbro(usize::from(i));
        }
    }

    /// Il timbro `i` del catalogo (anche per "Senti" nelle impostazioni).
    #[inline]
    pub fn suona_timbro(&self, i: usize) {
        if !self.acceso.load(Ordering::Relaxed) || i >= TIMBRI.len() {
            return;
        }
        self.richieste[i].fetch_add(1, Ordering::SeqCst);
        if self.dorme.load(Ordering::SeqCst) {
            let h = self.sveglia.load(Ordering::Acquire);
            if h != 0 {
                let _ = unsafe {
                    windows::Win32::System::Threading::SetEvent(windows::Win32::Foundation::HANDLE(
                        h as *mut core::ffi::c_void,
                    ))
                };
            }
        }
    }

    pub fn richieste_totali(&self) -> u32 {
        self.richieste.iter().map(|r| r.load(Ordering::Relaxed)).sum()
    }
}

mod wasapi {
    use std::sync::atomic::Ordering;

    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::System::Threading::{
        CreateEventW, GetCurrentThread, INFINITE, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
        WaitForSingleObject,
    };

    /// L'evento di WASAPI, chiuso comunque esca il flusso.
    struct Evento(HANDLE);

    impl Drop for Evento {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    use super::{CANALI, FREQUENZA, Suoni, TIMBRI, VOCI, Voce, aggiungi, genera, guadagno, mescola};

    type Visti = [u32; TIMBRI.len()];

    /// 20 ms di buffer, in unità da 100 ns.
    const BUFFER_100NS: i64 = 200_000;
    /// Dopo quanto silenzio il flusso si chiude.
    const SILENZIO_MS: u32 = 3000;

    /// Ci sono richieste non ancora viste?
    fn nuove_richieste(s: &Suoni, visti: &Visti) -> bool {
        s.richieste.iter().zip(visti).any(|(r, v)| r.load(Ordering::SeqCst) != *v)
    }

    /// Dorme finché non arriva una richiesta: prima si dice, poi si ricontrolla, così una richiesta arrivata in
    /// mezzo non si perde.
    fn dormi(s: &Suoni, visti: &Visti, sveglia: HANDLE) {
        s.dorme.store(true, Ordering::SeqCst);
        // Un SetEvent rimasto acceso senza richieste nuove (due suoni nello stesso frame) non apre WASAPI per niente.
        while !nuove_richieste(s, visti) {
            unsafe { WaitForSingleObject(sveglia, INFINITE) };
        }
        s.dorme.store(false, Ordering::SeqCst);
    }

    /// Il thread audio. WASAPI si apre solo alla richiesta (coi suoni spenti e nel banco senza suoni non si apre
    /// mai), ogni volta sull'uscita predefinita del momento.
    pub fn gira(s: &Suoni) -> ! {
        // Sopra il normale: con un solo periodo in coda, un ritardo del thread sarebbe un buco nel suono. Il thread
        // lavora pochi microsecondi ogni 10 ms e dorme il resto.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
        let sveglia = HANDLE(s.sveglia.load(Ordering::Acquire) as *mut core::ffi::c_void);
        // Tutto il catalogo, una volta: circa 2 secondi di suono in tutto, meno di 400 KB.
        let campioni: Vec<Vec<f32>> = (0..TIMBRI.len()).map(|i| genera(i, FREQUENZA)).collect();
        let mut visti: Visti = [0; TIMBRI.len()];
        // Fuori dal flusso: se l'uscita si rompe a metà, i suoni già presi ripartono sull'uscita nuova.
        let mut voci = [Voce::default(); VOCI];
        loop {
            dormi(s, &visti, sveglia);
            let mut aperto = false;
            let Err(e) = flusso(s, &mut visti, &mut voci, &campioni, &mut aperto) else {
                continue;
            };
            // Un flusso che funzionava e si è rotto (cuffie staccate): si riapre subito, coi suoni ancora da fare.
            let e = if aperto {
                // Un attimo perché Windows passi all'altra uscita predefinita.
                std::thread::sleep(std::time::Duration::from_millis(150));
                let mut di_nuovo = false;
                match flusso(s, &mut visti, &mut voci, &campioni, &mut di_nuovo) {
                    Ok(()) => continue,
                    Err(e) => e,
                }
            } else {
                e
            };
            log::warn!("suoni: {e}; riprovo alla prossima richiesta");
            s.guasto.store(true, Ordering::Release);
            std::thread::sleep(std::time::Duration::from_millis(500));
            // Le richieste arrivate mentre l'uscita mancava (anche durante la pausa) non si suonano dopo.
            voci = [Voce::default(); VOCI];
            for (v, r) in visti.iter_mut().zip(&s.richieste) {
                *v = r.load(Ordering::SeqCst);
            }
        }
    }

    /// Un flusso, dall'apertura alla chiusura dopo il silenzio. `aperto` diventa vero quando il flusso è partito.
    fn flusso(
        s: &Suoni,
        visti: &mut Visti,
        voci: &mut [Voce; VOCI],
        campioni: &[Vec<f32>],
        aperto: &mut bool,
    ) -> Result<(), String> {
        let e = |cosa: &'static str| move |x: windows::core::Error| format!("{cosa}: {x}");
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().map_err(e("COM"))?;
            let elenco: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(e("dispositivi audio"))?;
            let dispositivo =
                elenco.GetDefaultAudioEndpoint(eRender, eConsole).map_err(e("nessuna uscita audio"))?;
            let client: IAudioClient = dispositivo.Activate(CLSCTX_ALL, None).map_err(e("client audio"))?;
            let blocco = (CANALI * 4) as u16;
            let formato = WAVEFORMATEX {
                wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
                nChannels: CANALI as u16,
                nSamplesPerSec: FREQUENZA,
                nAvgBytesPerSec: FREQUENZA * u32::from(blocco),
                nBlockAlign: blocco,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    BUFFER_100NS,
                    0,
                    &formato,
                    None,
                )
                .map_err(e("formato audio"))?;
            let pronto = Evento(CreateEventW(None, false, false, None).map_err(e("evento audio"))?);
            client.SetEventHandle(pronto.0).map_err(e("evento audio"))?;
            let render: IAudioRenderClient = client.GetService().map_err(e("render audio"))?;
            let lato = client.GetBufferSize().map_err(e("buffer audio"))? as usize;
            // In coda si tiene un periodo del motore audio (di solito 10 ms), non tutto il buffer: un suono chiesto
            // adesso esce dopo al più un periodo, invece di finire dietro al silenzio già scritto.
            let mut periodo_100ns = 100_000i64;
            let _ = client.GetDevicePeriod(Some(&mut periodo_100ns), None);
            let obiettivo =
                ((periodo_100ns as f64 / 1e7 * f64::from(FREQUENZA)).ceil() as usize).clamp(1, lato);
            let periodo_ms = ((periodo_100ns / 10_000) as u32).max(1);
            s.guasto.store(false, Ordering::Release);

            let mut misto = vec![0f32; lato * CANALI];
            let mut partito = false;
            let mut silenzio_ms = 0u32;

            loop {
                // Le richieste nuove diventano voci.
                let mut nuove = false;
                for (i, r) in s.richieste.iter().enumerate() {
                    let n = r.load(Ordering::SeqCst);
                    while visti[i] != n {
                        visti[i] = visti[i].wrapping_add(1);
                        aggiungi(voci, i);
                        nuove = true;
                    }
                }
                if !partito && !voci.iter().any(|v| v.attiva) {
                    return Ok(()); // svegliato senza niente da suonare
                }
                if nuove {
                    silenzio_ms = 0;
                }
                // Si riempie fino a un periodo in coda.
                let occupato = client.GetCurrentPadding().map_err(e("audio"))? as usize;
                let liberi = obiettivo.saturating_sub(occupato).min(lato.saturating_sub(occupato));
                if liberi > 0 {
                    let dati = render.GetBuffer(liberi as u32).map_err(e("audio"))?;
                    let parte = &mut misto[..liberi * CANALI];
                    let resta = mescola(voci, campioni, guadagno(s.volume()), parte);
                    std::ptr::copy_nonoverlapping(parte.as_ptr(), dati.cast::<f32>(), parte.len());
                    render.ReleaseBuffer(liberi as u32, 0).map_err(e("audio"))?;
                    if !resta {
                        silenzio_ms += periodo_ms;
                    }
                }
                if !partito {
                    client.Start().map_err(e("avvio audio"))?;
                    partito = true;
                    *aperto = true;
                    s.guasto.store(false, Ordering::Release);
                    s.suonati.fetch_add(1, Ordering::Relaxed);
                }
                if silenzio_ms >= SILENZIO_MS && !voci.iter().any(|v| v.attiva) {
                    // Si chiude: la prossima richiesta riapre sull'uscita predefinita di quel momento.
                    let _ = client.Stop();
                    return Ok(());
                }
                if WaitForSingleObject(pronto.0, 200) != WAIT_OBJECT_0 {
                    // Nessun evento in 200 ms: conta come silenzio. Un'uscita persa dà errore alla prossima chiamata.
                    silenzio_ms += 200;
                }
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn tutti_i_timbri_sono_morbidi_e_non_fanno_clic() {
        for (i, nome) in TIMBRI.iter().enumerate() {
            let c = genera(i, FREQUENZA);
            assert!(c.len() > 1000 && c.len() < FREQUENZA as usize, "{nome} {}", c.len());
            assert!(c.iter().all(|v| v.is_finite() && v.abs() <= 0.601), "{nome}");
            // Inizio e fine a zero: niente scatto quando parte o finisce.
            assert!(c[0].abs() < 0.01 && c[c.len() - 1].abs() < 0.01, "{nome}");
            let picco = c.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(picco > 0.1, "{nome} quasi muto: {picco}");
        }
    }

    #[test]
    fn i_timbri_sono_tutti_diversi_e_si_trovano_per_nome() {
        let c: Vec<Vec<f32>> = (0..TIMBRI.len()).map(|i| genera(i, FREQUENZA)).collect();
        for i in 0..c.len() {
            for j in i + 1..c.len() {
                assert_ne!(c[i], c[j], "{} e {}", TIMBRI[i], TIMBRI[j]);
            }
        }
        assert!(TIMBRI.len() >= 30);
        assert_eq!(indice("blip"), Some(0));
        assert_eq!(indice("Bell Soft"), TIMBRI.iter().position(|n| *n == "Bell Soft"));
        assert_eq!(indice(NESSUNO), None);
        assert_eq!(indice("Pistol"), None);
    }

    fn passaggi_per_zero(c: &[f32]) -> usize {
        c.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count()
    }

    #[test]
    fn tick_acuto_e_thump_grave() {
        let colpo = genera(indice("Tick").unwrap(), FREQUENZA);
        let errore = genera(indice("Thump").unwrap(), FREQUENZA);
        // Passaggi per zero al secondo: circa il doppio della frequenza.
        let hz = |c: &[f32]| passaggi_per_zero(c) as f64 / (c.len() as f64 / f64::from(FREQUENZA)) / 2.0;
        assert!(hz(&colpo) > 900.0, "{}", hz(&colpo));
        assert!(hz(&errore) < 260.0, "{}", hz(&errore));
    }

    #[test]
    fn il_volume_va_da_zero_al_pieno() {
        assert_eq!(guadagno(0.0), 0.0);
        assert_eq!(guadagno(100.0), 1.0);
        assert_eq!(guadagno(50.0), 0.25);
        assert_eq!(guadagno(400.0), 1.0);
    }

    #[test]
    fn la_mescola_suona_tutto_e_poi_si_spegne() {
        let campioni = vec![vec![0.5f32; 10], vec![0.75f32; 4], vec![]];
        let mut voci = [Voce::default(); 4];
        aggiungi(&mut voci, 0);
        aggiungi(&mut voci, 1);
        let mut uscita = [0f32; 12]; // 6 frame stereo
        assert!(mescola(&mut voci, &campioni, 1.0, &mut uscita));
        // I primi 4 frame hanno le due voci insieme, tagliate a 1.
        assert_eq!(&uscita[..2], &[1.0, 1.0]);
        assert_eq!(&uscita[8..10], &[0.5, 0.5]);
        assert!(!voci[1].attiva, "la seconda voce è finita");
        assert!(!mescola(&mut voci, &campioni, 0.5, &mut uscita));
        assert_eq!(&uscita[..2], &[0.25, 0.25]);
        assert_eq!(&uscita[8..], &[0.0; 4]);
        assert!(voci.iter().all(|v| !v.attiva));
    }

    #[test]
    fn con_tutte_le_voci_occupate_cede_la_piu_vecchia() {
        let mut voci = [Voce { suono: 0, pos: 5, attiva: true }; 3];
        voci[1].pos = 50;
        aggiungi(&mut voci, 2);
        assert_eq!(voci[1], Voce { suono: 2, pos: 0, attiva: true });
    }

    #[test]
    fn spenti_non_si_chiede_niente() {
        let s = Suoni::muti();
        s.scegli(&["Blip", "Tap", "Tick", "Thump", "Drop"]);
        s.suona(Suono::Colpo);
        assert_eq!(s.richieste_totali(), 0);
        s.imposta(true, 60.0);
        s.suona(Suono::Colpo);
        s.suona(Suono::Errore);
        assert_eq!(s.richieste_totali(), 2);
        s.imposta(true, 0.0);
        s.suona(Suono::Colpo);
        assert_eq!(s.richieste_totali(), 2, "volume a 0 vale spento");
    }

    #[test]
    fn ogni_evento_suona_il_suo_timbro_e_off_niente() {
        let s = Suoni::muti();
        s.imposta(true, 60.0);
        s.scegli(&["Pew", "Tap", "Ding", "Off", "Chime"]);
        s.suona(Suono::Sparo);
        s.suona(Suono::Raffica);
        s.suona(Suono::Raffica);
        s.suona(Suono::Colpo);
        s.suona(Suono::Errore);
        let r = |nome: &str| {
            let i = TIMBRI.iter().position(|n| *n == nome).unwrap();
            s.richieste[i].load(Ordering::SeqCst)
        };
        assert_eq!((r("Pew"), r("Tap"), r("Ding"), r("Thump")), (1, 2, 1, 0));
        assert_eq!(s.richieste_totali(), 4);
        // Un nome sconosciuto vale Off.
        s.scegli(&["Pistol", "nessuno", "Tick", "Thump", "Blip"]);
        s.suona(Suono::Sparo);
        s.suona(Suono::Raffica);
        assert_eq!(s.richieste_totali(), 4);
    }
}
