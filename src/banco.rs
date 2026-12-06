//! Il banco di prova (`aimpro --bench`): gira da solo, misura ed esce.
//!
//! Fasi: menu fermo, menu col mouse che si muove, giro con vsync spento, giro con vsync acceso, giro con il limite
//! di fps alla frequenza dello schermo e al doppio, giro col pannello F3, giro coi suoni, giro con un clic ogni
//! 10 ms, giro negli altri cinque scenari, riepilogo, statistiche ferme e col mouse che si muove, pausa, finestra
//! ridotta a icona. Gira senza clic di chi guarda: chiede da sé il primo piano.
//!
//! Ogni fase ha le sue soglie di consumo (`Soglia`): memoria, CPU e lavoro del frame. Una fase sopra soglia esce
//! NON VALIDA, come una fase che non ha misurato quello che dice.
//!
//! Nelle fasi di giro un thread simula il mouse con `SendInput` (movimento ogni millisecondo, un clic ogni
//! 250 ms, o 10 ms nella fase dei clic fitti), **solo se la finestra di aimpro è in primo piano**: un clic simulato non deve mai finire in un altro
//! programma. L'input simulato passa dal Raw Input come quello vero; il cursore di Windows resta fermo, bloccato
//! al centro della finestra. Nel menu il thread manda invece messaggi di movimento alla finestra, senza clic e
//! senza muovere il cursore. Prima di cambiare fase il thread si ferma e lo conferma.
//!
//! A fine fase controlla di aver misurato quello che dice il nome (`verifica`): se no, la riga è NON VALIDA.
//!
//! Per ogni fase scrive: frame, fps, frame time e jitter, count→present, clic→present, CPU del processo,
//! allocazioni per frame, modalità di presentazione. Scrive anche gli istanti QPC di inizio e fine di ogni fase, per
//! tagliare il CSV di PresentMon (`--qpc_time`) sulle stesse fasi.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};

use crate::allocazioni;
use crate::app::{App, Stato};
use crate::home::Pagina;
use crate::interfaccia::Azione;
use crate::sistema;
use crate::tempo;

/// Il lato, in pixel, del quadrato al centro della finestra in cui si muove il cursore nella fase del menu col mouse.
const LATO_MENU: i32 = 200;

/// Le pagine della home che il banco misura da sole (la home con gli scenari è il "menu").
#[derive(Clone, Copy, Debug, PartialEq)]
enum PaginaBanco {
    Playlist,
    Statistiche,
}

impl PaginaBanco {
    fn pagina(self) -> Pagina {
        match self {
            PaginaBanco::Playlist => Pagina::Home,
            PaginaBanco::Statistiche => Pagina::Statistiche,
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Tipo {
    Menu,
    /// Il menu con il mouse che si muove sopra (senza clic): deve restare a 60 frame al secondo al massimo.
    MenuMouse,
    Giro {
        vsync: bool,
        limite_per_hz: f64,
        pannello: bool,
        /// I suoni accesi: ogni clic simulato fa partire il suono di errore (o colpo e comparsa).
        suoni: bool,
        /// L'id dello scenario del giro.
        scenario: &'static str,
        /// Un clic simulato ogni tanti millisecondi.
        clic_ms: i64,
    },
    Riepilogo,
    Pausa,
    Icona,
    /// Una pagina della home (playlist o statistiche), ferma o col mouse che si muove sopra (come il menu: 60 frame
    /// al secondo al massimo).
    Pagina {
        quale: PaginaBanco,
        mouse: bool,
    },
    /// L'avvio del programma, misurato prima delle altre fasi: dall'inizio di `main` al primo frame del menu.
    Avvio,
}

#[derive(Clone, Copy, Debug)]
struct Fase {
    nome: &'static str,
    tipo: Tipo,
    secondi: f64,
    /// Le soglie di consumo della fase (`None` solo per il riscaldamento).
    soglia: Option<Soglia>,
}

/// Le soglie di consumo di una fase: se una misura le supera, la fase esce NON VALIDA. Servono a fermare le PR che
/// fanno crescere i consumi senza dirlo: per alzarne una si cambia qui, con il perché nel CLAUDE.md.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Soglia {
    /// Set di lavoro privato a fine fase (la colonna "Memoria" di Gestione attività), in MB.
    memoria_mb: f64,
    /// CPU del processo a cicli, in percentuale di un core (`None`: nel giro senza limite un core è pieno per scelta).
    cpu: Option<f64>,
    /// Mediana del lavoro del frame del giro (dalla lettura del mouse al ritorno di `present`), in ms.
    lavoro_ms: Option<f64>,
    /// Solo per la fase "avvio": dall'inizio di `main` al primo frame del menu presentato, in ms.
    avvio_ms: Option<f64>,
}

/// Memoria massima in ogni fase. Misurato il 25/11 (cinque banchi): fra 57 e 64 MB in tutti gli stati.
const MEMORIA_MB: f64 = 70.0;

/// Tempo massimo dalla creazione del processo al primo frame del menu. Misurato il 05/12 (`aimpro --avvio`, 12 avvii
/// a cache calda e uno di una copia nuova): 477-486 ms, 706 al primo avvio; la fase del banco 580 ms. La soglia
/// sta circa il 40% sopra il primo avvio.
const AVVIO_MS: f64 = 1000.0;

const fn soglia(cpu: f64) -> Option<Soglia> {
    Some(Soglia { memoria_mb: MEMORIA_MB, cpu: Some(cpu), lavoro_ms: None, avvio_ms: None })
}

const fn soglia_giro(cpu: Option<f64>, lavoro_ms: f64) -> Option<Soglia> {
    Some(Soglia { memoria_mb: MEMORIA_MB, cpu, lavoro_ms: Some(lavoro_ms), avvio_ms: None })
}

/// Un numero con la virgola, come si scrive in italiano.
fn virgola(x: f64, decimali: usize) -> String {
    format!("{x:.decimali$}").replace('.', ",")
}

/// Il motivo per cui le misure di una fase superano le sue soglie, oppure `None` se stanno sotto (o uguali).
fn oltre_soglia(
    s: Soglia,
    memoria_mb: f64,
    cpu: f64,
    lavoro_ms: Option<f64>,
    avvio_ms: Option<f64>,
) -> Option<String> {
    let mut motivi = Vec::new();
    if memoria_mb > s.memoria_mb {
        motivi.push(format!(
            "memoria {} MB oltre la soglia di {} MB",
            virgola(memoria_mb, 1),
            virgola(s.memoria_mb, 0)
        ));
    }
    if let Some(max) = s.cpu
        && cpu > max
    {
        motivi.push(format!("CPU {}% di un core oltre la soglia del {}%", virgola(cpu, 1), virgola(max, 0)));
    }
    if let (Some(max), Some(l)) = (s.lavoro_ms, lavoro_ms)
        && l > max
    {
        motivi.push(format!(
            "lavoro del frame {} ms oltre la soglia di {} ms",
            virgola(l, 3),
            virgola(max, 3)
        ));
    }
    if let (Some(max), Some(a)) = (s.avvio_ms, avvio_ms)
        && a > max
    {
        motivi.push(format!("avvio {} ms oltre la soglia di {} ms", virgola(a, 0), virgola(max, 0)));
    }
    if motivi.is_empty() { None } else { Some(motivi.join("; ")) }
}

/// I tempi dell'avvio: per ogni tappa i millisecondi dalla prima (l'inizio di `main`).
fn tempi_tappe(tappe: &[sistema::Tappa]) -> Vec<(&'static str, f64)> {
    let Some(inizio) = tappe.first().map(|t| t.qpc) else { return Vec::new() };
    tappe.iter().map(|t| (t.nome, tempo::ms(t.qpc - inizio))).collect()
}

/// La frequenza dello schermo su cui sono state misurate le soglie di CPU delle fasi col limite di fps.
const HZ_SOGLIE: f64 = 240.0;

/// Le soglie di CPU delle fasi col limite (un multiplo degli Hz dello schermo) valgono solo vicino a `HZ_SOGLIE`: con
/// un'altra frequenza il lavoro per secondo cambia, e la CPU si scrive senza confronto.
fn soglia_cpu_vale(tipo: &Tipo, hz_schermo: f64) -> bool {
    match tipo {
        Tipo::Giro { limite_per_hz, .. } if *limite_per_hz > 0.0 => (hz_schermo - HZ_SOGLIE).abs() <= 5.0,
        _ => true,
    }
}

/// Dall'inizio di `main` al primo frame del menu presentato, in ms (`None` se non c'è ancora stato).
fn durata_avvio(tappe: &[sistema::Tappa]) -> Option<f64> {
    tempi_tappe(tappe).into_iter().find(|(n, _)| *n == sistema::PRIMO_MENU).map(|(_, ms)| ms)
}

/// Con `aimpro --avvio file`: aggiunge al file (CSV) una riga con i tempi dell'avvio appena finito, in ms dalla
/// creazione del processo: prima di `main`, poi ogni tappa. La prima riga del file dice i nomi delle colonne.
pub fn scrivi_avvio(file: &std::path::Path) {
    let tappe = sistema::tappe_memoria();
    let prima = sistema::prima_di_main_ms();
    let mut riga = format!("{prima:.2}");
    let mut intestazione = "\"creazione del processo → main\"".to_string();
    for (nome, ms) in tempi_tappe(&tappe) {
        let _ = write!(riga, ",{:.2}", prima + ms);
        let _ = write!(intestazione, ",\"{nome}\"");
    }
    let nuovo = !file.exists();
    if let Some(cartella) = file.parent() {
        let _ = std::fs::create_dir_all(cartella);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        use std::io::Write as _;
        if nuovo {
            let _ = writeln!(f, "{intestazione}");
        }
        let _ = writeln!(f, "{riga}");
    }
}

struct Partenza {
    qpc: i64,
    cpu: sistema::Cpu,
    cpu_banco: sistema::Cpu,
    allocazioni: u64,
    alloc_wgpu: u64,
    alloc_nostre: u64,
    frame: u64,
    eventi: u64,
    simulati: u64,
    iniettati: u64,
    suoni_richiesti: u32,
    suoni_partiti: u32,
}

pub struct Banco {
    fasi: Vec<Fase>,
    indice: usize,
    partenza: Option<Partenza>,
    uscita: PathBuf,
    testo: String,
    /// Una riga per fase: le misure contro le soglie.
    soglie: String,
    csv_fasi: String,
    inietta: Arc<AtomicBool>,
    /// Con `inietta`: anche i clic (solo nel giro, nel menu premerebbero i pulsanti).
    clic: Arc<AtomicBool>,
    /// Ogni quanti millisecondi un clic, nella fase di giro in corso.
    ogni_clic_ms: Arc<AtomicI64>,
    /// Movimenti mandati dal thread del banco, con SendInput nel giro o come messaggi nel menu.
    iniettati: Arc<AtomicU64>,
    /// Il thread del mouse è fermo: l'ha visto `inietta` falso e non manderà niente finché non torna vero.
    fermo: Arc<AtomicBool>,
    /// Dov'era il cursore di Windows prima del banco: ci torna alla fine.
    cursore_prima: Option<(i32, i32)>,
    fine: Arc<AtomicBool>,
    hwnd: Arc<AtomicI64>,
    /// CPU usata dal thread che simula il mouse (bit di un f64), da togliere a quella del processo.
    cpu_banco: Arc<[AtomicU64; 2]>,
    avvio: i64,
    attesa_primo_piano: u32,
    /// Ripartenze della fase in corso.
    ripartenze: u32,
    /// La fase in corso ha perso il primo piano più di 3 volte: la sua riga non vale.
    non_valida: bool,
    note: String,
}

/// Libera il cursore di Windows e lo rimette dov'era prima del banco.
fn rimetti_cursore(dove: Option<(i32, i32)>) {
    sistema::libera_cursore();
    if let Some((x, y)) = dove {
        sistema::sposta_cursore(x, y);
    }
}

/// Comunque finisca il banco (fine normale o finestra chiusa), il cursore torna libero e al suo posto.
impl Drop for Banco {
    fn drop(&mut self) {
        self.ferma_mouse();
        self.fine.store(true, Ordering::Release);
        rimetti_cursore(self.cursore_prima);
    }
}

impl Banco {
    pub fn new(uscita: PathBuf, secondi_giro: f64) -> Self {
        let g = secondi_giro;
        // Le soglie: misurate il 25/11 su questo PC (240 Hz) con margine; il perché di ognuna nel CLAUDE.md.
        let fasi = vec![
            Fase {
                nome: "avvio",
                tipo: Tipo::Avvio,
                secondi: 0.0,
                soglia: Some(Soglia {
                    memoria_mb: MEMORIA_MB,
                    cpu: None,
                    lavoro_ms: None,
                    avvio_ms: Some(AVVIO_MS),
                }),
            },
            Fase {
                nome: "riscaldamento",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: 3.0,
                soglia: None,
            },
            Fase { nome: "menu fermo", tipo: Tipo::Menu, secondi: 8.0, soglia: soglia(1.0) },
            Fase {
                nome: "menu, mouse in movimento",
                tipo: Tipo::MenuMouse,
                secondi: 5.0,
                soglia: soglia(8.0),
            },
            Fase {
                nome: "giro, vsync spento",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase {
                nome: "giro, vsync acceso",
                tipo: Tipo::Giro {
                    vsync: true,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: g,
                // Col vsync il core lavora a frequenza bassa (10% di CPU) e lo scenario ha 6 sfere invece di una
                // (scatto, fino al 06/12/2026): il lavoro del frame misurato è 0,32-0,39 ms contro 0,23 a vsync
                // spento sullo stesso scenario.
                soglia: soglia_giro(Some(13.0), 0.40),
            },
            Fase {
                nome: "giro, vsync spento, limite = Hz schermo",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 1.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(Some(18.0), 0.30),
            },
            Fase {
                nome: "giro, vsync spento, limite = 2 x Hz schermo",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 2.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(Some(30.0), 0.30),
            },
            Fase {
                nome: "giro, vsync spento, pannello F3 aperto",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: true,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.35),
            },
            Fase {
                nome: "giro, vsync spento, suoni accesi",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: true,
                    scenario: "1wall6targets-te",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            // Come "giro, vsync spento" ma con un clic ogni 10 ms: almeno mille clic in 15 secondi, per una mediana di
            // clic→present che non dipenda da qualche decina di campioni.
            Fase {
                nome: "giro, vsync spento, un clic ogni 10 ms",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall6targets-te",
                    clic_ms: 10,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            // Gli altri scenari, a vsync spento senza limite: più sfere, moto, tracking.
            Fase {
                nome: "giro, vsync spento, scenario 1wall5targets_pasu",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "1wall5targets-pasu",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase {
                nome: "giro, vsync spento, scenario SmoothBot",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "smoothbot",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase {
                nome: "giro, vsync spento, bersaglio in metri (prova SmoothBot)",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "prova-smoothbot",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase {
                nome: "giro, vsync spento, scenario Whisphere",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "whisphere",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase {
                nome: "giro, vsync spento, scenario Tile Frenzy",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "tile-frenzy",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase {
                nome: "giro, vsync spento, scenario domiSwitch",
                tipo: Tipo::Giro {
                    vsync: false,
                    limite_per_hz: 0.0,
                    pannello: false,
                    suoni: false,
                    scenario: "domiswitch",
                    clic_ms: 250,
                },
                secondi: g,
                soglia: soglia_giro(None, 0.30),
            },
            Fase { nome: "riepilogo fermo", tipo: Tipo::Riepilogo, secondi: 5.0, soglia: soglia(1.0) },
            Fase {
                nome: "home con le playlist, ferma",
                tipo: Tipo::Pagina { quale: PaginaBanco::Playlist, mouse: false },
                secondi: 5.0,
                soglia: soglia(1.0),
            },
            Fase {
                nome: "home con le playlist, mouse in movimento",
                tipo: Tipo::Pagina { quale: PaginaBanco::Playlist, mouse: true },
                secondi: 5.0,
                soglia: soglia(8.0),
            },
            Fase {
                nome: "statistiche ferme",
                tipo: Tipo::Pagina { quale: PaginaBanco::Statistiche, mouse: false },
                secondi: 5.0,
                soglia: soglia(1.0),
            },
            Fase {
                nome: "statistiche, mouse in movimento",
                tipo: Tipo::Pagina { quale: PaginaBanco::Statistiche, mouse: true },
                secondi: 5.0,
                soglia: soglia(8.0),
            },
            Fase { nome: "pausa", tipo: Tipo::Pausa, secondi: 8.0, soglia: soglia(1.0) },
            Fase { nome: "ridotta a icona", tipo: Tipo::Icona, secondi: 8.0, soglia: soglia(1.0) },
        ];
        Banco {
            fasi,
            indice: 0,
            partenza: None,
            uscita,
            testo: String::new(),
            soglie: String::new(),
            csv_fasi: "fase,qpc_inizio,qpc_fine,frequenza_qpc,valida\n".to_string(),
            inietta: Arc::new(AtomicBool::new(false)),
            clic: Arc::new(AtomicBool::new(false)),
            ogni_clic_ms: Arc::new(AtomicI64::new(250)),
            iniettati: Arc::new(AtomicU64::new(0)),
            fermo: Arc::new(AtomicBool::new(true)),
            cursore_prima: sistema::posizione_cursore(),
            fine: Arc::new(AtomicBool::new(false)),
            hwnd: Arc::new(AtomicI64::new(0)),
            cpu_banco: Arc::new([AtomicU64::new(0), AtomicU64::new(0)]),
            avvio: tempo::qpc(),
            attesa_primo_piano: 0,
            ripartenze: 0,
            non_valida: false,
            note: String::new(),
        }
    }

    /// Avvia il thread che simula il mouse.
    pub fn avvia(&mut self, hwnd: isize) {
        self.hwnd.store(hwnd as i64, Ordering::Release);
        // Sicurezza: se qualcosa si blocca, il banco esce comunque e lascia libero lo schermo.
        // Ogni fase può ripartire fino a 3 volte (con 5 s di attesa del primo piano): il limite ne tiene conto.
        let limite = self.fasi.iter().map(|f| 4.0 * (f.secondi + 5.0)).sum::<f64>() + 30.0;
        let cursore_prima = self.cursore_prima;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(limite));
            eprintln!("aimpro --bench: tempo massimo superato, esco");
            rimetti_cursore(cursore_prima);
            std::process::exit(3);
        });
        let (inietta, fine, h) = (self.inietta.clone(), self.fine.clone(), self.hwnd.clone());
        let clic = self.clic.clone();
        let ogni_clic_ms = self.ogni_clic_ms.clone();
        let iniettati = self.iniettati.clone();
        let fermo = self.fermo.clone();
        let cpu = self.cpu_banco.clone();
        std::thread::Builder::new()
            .name("aimpro-banco-mouse".into())
            .spawn(move || {
                let attesa = tempo::Attesa::new();
                let mut prossimo = tempo::qpc();
                let mut passo: i64 = 0;
                let mut centro_menu = None;
                while !fine.load(Ordering::Acquire) {
                    if !sistema::menu_presentato() {
                        // Prima del primo frame del menu niente misure: la prima lettura della CPU calibra i cicli
                        // (60 ms di un core), e starebbe dentro il tempo dell'avvio che la fase "avvio" misura.
                        fermo.store(true, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        prossimo = tempo::qpc();
                        continue;
                    }
                    let c = sistema::cpu_thread();
                    cpu[0].store(c.tempo_ms.to_bits(), Ordering::Release);
                    cpu[1].store(c.cicli_ms.to_bits(), Ordering::Release);
                    if !inietta.load(Ordering::SeqCst) {
                        fermo.store(true, Ordering::SeqCst);
                        // Fuori dalle fasi col mouse il thread dorme: niente CPU sprecata.
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        prossimo = tempo::qpc();
                        continue;
                    }
                    fermo.store(false, Ordering::SeqCst);
                    prossimo += tempo::tick(1.0);
                    attesa.fino_a(prossimo);
                    // Durante l'attesa la fase può essere finita: si ricontrolla prima di mandare.
                    if !inietta.load(Ordering::SeqCst) {
                        continue;
                    }
                    let hwnd = h.load(Ordering::Acquire) as isize;
                    if centro_menu.is_none() {
                        centro_menu = sistema::centro_finestra(hwnd);
                    }
                    // Avanti e indietro: 150 ms a destra, 150 ms a sinistra; un po' su e giù.
                    let dx = if (passo / 150) % 2 == 0 { 4 } else { -4 };
                    let dy = if (passo / 400) % 2 == 0 { 1 } else { -1 };
                    let mandato = if clic.load(Ordering::Acquire) {
                        // Nel giro: SendInput, che passa dal Raw Input come un mouse vero. Il cursore di Windows
                        // resta fermo, perché nel giro è bloccato al centro della finestra.
                        sistema::simula_movimento(hwnd, dx, dy)
                    } else {
                        // Nel menu: un messaggio di movimento alla finestra, in un quadrato al centro. Il menu lo
                        // vede come un movimento vero, il cursore di Windows non si muove.
                        let (cx, cy) = centro_menu.unwrap_or((0, 0));
                        let x = cx + (passo % LATO_MENU as i64) as i32 - LATO_MENU / 2;
                        let y = cy + ((passo / 7) % LATO_MENU as i64) as i32 - LATO_MENU / 2;
                        sistema::manda_movimento_alla_finestra(hwnd, x, y)
                    };
                    if mandato {
                        iniettati.fetch_add(1, Ordering::Relaxed);
                    }
                    let ogni = ogni_clic_ms.load(Ordering::Acquire).max(1);
                    if passo % ogni == ogni / 2 && clic.load(Ordering::Acquire) {
                        sistema::simula_clic(hwnd);
                    }
                    passo += 1;
                }
            })
            .expect("thread del banco");
    }

    fn cpu_banco(&self) -> sistema::Cpu {
        sistema::Cpu {
            tempo_ms: f64::from_bits(self.cpu_banco[0].load(Ordering::Acquire)),
            cicli_ms: f64::from_bits(self.cpu_banco[1].load(Ordering::Acquire)),
        }
    }

    /// Ferma il thread del mouse e aspetta che lo confermi (al massimo 100 ms): dopo, non parte più niente, né un
    /// movimento col cursore libero né un clic sul menu.
    fn ferma_mouse(&self) {
        self.inietta.store(false, Ordering::SeqCst);
        self.clic.store(false, Ordering::SeqCst);
        let inizio = std::time::Instant::now();
        while !self.fermo.load(Ordering::SeqCst) && inizio.elapsed() < std::time::Duration::from_millis(100) {
            std::thread::yield_now();
        }
    }

    fn entra(&mut self, app: &mut App, f: Fase) {
        self.ferma_mouse();
        if !matches!(f.tipo, Tipo::Giro { .. }) {
            app.mostra_pannello(false);
        }
        app.imposta_suoni_banco(matches!(f.tipo, Tipo::Giro { suoni: true, .. }));
        if !matches!(f.tipo, Tipo::Avvio) {
            // La calibrazione dei cicli (60 ms di un core, una volta sola) dopo l'avvio, che è già finito col primo frame
            // del menu: dentro starebbe nel tempo misurato. Qui viene prima di tutte le fasi che misurano la CPU.
            sistema::cicli_per_ms();
        }
        match f.tipo {
            Tipo::Avvio => {}
            Tipo::Menu | Tipo::MenuMouse => {
                if let Some(w) = &app.finestra {
                    w.set_minimized(false);
                }
                app.torna_al_menu();
                // Il menu è la pagina iniziale della home, con gli scenari.
                app.home.pagina = Pagina::Home;
                app.home.scheda = crate::home::Scheda::ScenariAimpro;
                if matches!(f.tipo, Tipo::MenuMouse) {
                    // Movimenti mandati alla finestra come messaggi (sono quelli a chiedere i ridisegni del
                    // menu), senza clic e senza muovere il cursore di Windows.
                    self.clic.store(false, Ordering::Release);
                    self.inietta.store(true, Ordering::Release);
                }
            }
            Tipo::Giro { vsync, limite_per_hz, pannello, scenario, clic_ms, .. } => {
                self.ogni_clic_ms.store(clic_ms, Ordering::Release);
                app.mostra_pannello(pannello);
                let limite = (app.hz_schermo * limite_per_hz).round() as u32;
                app.imposta_vsync_e_limite(vsync, limite);
                app.scegli_scenario(scenario);
                // Il banco misura il giro col punteggio dal vivo acceso (il caso che costa di più).
                app.config.punteggio_dal_vivo = true;
                app.inizia_giro();
                // Il conto alla rovescia non si misura: il giro parte subito.
                app.salta_conto();
                self.clic.store(true, Ordering::Release);
                self.inietta.store(true, Ordering::Release);
            }
            Tipo::Riepilogo => {
                // Il giro della fase prima finisce qui: si vede il riepilogo con i suoi numeri.
                app.mostra_pannello(false);
                app.termina_giro();
            }
            Tipo::Pausa => {
                app.imposta_vsync_e_limite(false, 0);
                app.scegli_scenario("1wall6targets-te");
                app.inizia_giro();
                app.salta_conto();
                app.pausa();
            }
            Tipo::Pagina { quale, mouse } => {
                match quale {
                    PaginaBanco::Statistiche => {
                        // Una pagina con giri, grafici e punti deboli da disegnare, non una pagina vuota.
                        app.prepara_statistiche_banco();
                        app.esegui(Azione::Statistiche);
                    }
                    PaginaBanco::Playlist => {
                        // La home con l'elenco delle playlist e una playlist aperta a destra.
                        app.torna_al_menu();
                        app.home.pagina = Pagina::Home;
                        app.home.scheda = crate::home::Scheda::PlaylistAimpro;
                    }
                }
                if mouse {
                    // Come nel menu: movimenti mandati alla finestra come messaggi, senza clic.
                    self.clic.store(false, Ordering::Release);
                    self.inietta.store(true, Ordering::Release);
                }
            }
            Tipo::Icona => {
                app.inizia_giro();
                if let Some(w) = &app.finestra {
                    w.set_minimized(true);
                }
                app.pausa();
            }
        }
        self.partenza = Some(Partenza {
            qpc: tempo::qpc(),
            cpu: sistema::cpu_processo(),
            cpu_banco: self.cpu_banco(),
            allocazioni: allocazioni::totale(),
            alloc_wgpu: app.alloc_wgpu,
            alloc_nostre: app.alloc_nostre,
            frame: app.frame_disegnati,
            eventi: app.ingresso.eventi.load(Ordering::Relaxed),
            simulati: app.ingresso.simulati.load(Ordering::Relaxed),
            iniettati: self.iniettati.load(Ordering::Relaxed),
            suoni_richiesti: app.suoni_richiesti(),
            suoni_partiti: app.suoni_partiti(),
        });
    }

    fn chiudi_fase(&mut self, app: &mut App, f: Fase, p: &Partenza) {
        let ora = tempo::qpc();
        let durata_ms = tempo::ms(ora - p.qpc);
        let cpu = (sistema::cpu_processo() - p.cpu) - (self.cpu_banco() - p.cpu_banco);
        let frame = app.frame_disegnati - p.frame;
        let alloc = allocazioni::totale() - p.allocazioni;
        let eventi = app.ingresso.eventi.load(Ordering::Relaxed) - p.eventi;
        let m = app.latenza.misure();
        let presentazione =
            app.grafica.as_ref().map_or(String::new(), |g| format!("{:?}", g.presentazione()));
        let fps = frame as f64 / (durata_ms / 1000.0);
        let r = |x: &crate::misure::Riassunto| {
            if x.n == 0 { "-".to_string() } else { format!("{:.2} / {:.2}", x.mediana, x.p99) }
        };
        // Per frame time e count→present anche 99,9° percentile e massimo: a migliaia di fps i picchi rari
        // restano sotto il 99°.
        let r4 = |x: &crate::misure::Riassunto| {
            if x.n == 0 {
                "-".to_string()
            } else {
                format!("{:.2} / {:.2} / {:.2} / {:.2}", x.mediana, x.p99, x.p999, x.massimo)
            }
        };
        if let Some(motivo) =
            self.verifica(app, f, p, frame, (m.count_present_vecchio.n, m.clic_present.n), durata_ms)
        {
            self.non_valida = true;
            let _ = writeln!(self.note, "- {}: NON VALIDA, {}", f.nome, motivo);
        }
        let nel_giro = matches!(f.tipo, Tipo::Giro { .. });
        let mem = sistema::memoria();
        let memoria_mb = sistema::Memoria::mb(mem.privata);
        let cpu_cicli = cpu.cicli_ms / durata_ms * 100.0;
        let lavoro = (nel_giro && m.lavoro.n > 0).then_some(m.lavoro.mediana);
        // L'avvio dalla creazione del processo (caricamento dell'.exe e delle DLL compresi), come nel file di --avvio.
        let avvio = if matches!(f.tipo, Tipo::Avvio) {
            durata_avvio(&sistema::tappe_memoria()).map(|d| sistema::prima_di_main_ms() + d)
        } else {
            None
        };
        if let Some(mut s) = f.soglia {
            if !soglia_cpu_vale(&f.tipo, app.hz_schermo) {
                s.cpu = None;
            }
            let fuori = oltre_soglia(s, memoria_mb, cpu_cicli, lavoro, avvio);
            let _ = writeln!(
                self.soglie,
                "| {} | {} / {} | {} | {} | {} | {} |",
                f.nome,
                virgola(memoria_mb, 1),
                virgola(s.memoria_mb, 0),
                s.cpu.map_or("-".into(), |c| format!("{} / {}", virgola(cpu_cicli, 1), virgola(c, 0))),
                match (s.lavoro_ms, lavoro) {
                    (Some(max), Some(l)) => format!("{} / {}", virgola(l, 3), virgola(max, 3)),
                    _ => "-".into(),
                },
                match (s.avvio_ms, avvio) {
                    (Some(max), Some(a)) => format!("{} / {}", virgola(a, 0), virgola(max, 0)),
                    _ => "-".into(),
                },
                if fuori.is_some() { "oltre" } else { "sotto" },
            );
            if let Some(motivo) = fuori {
                self.non_valida = true;
                let _ = writeln!(self.note, "- {}: NON VALIDA, consumi oltre soglia: {}", f.nome, motivo);
            }
        }
        let nome =
            if self.non_valida { format!("{} (NON VALIDA: vedi le note)", f.nome) } else { f.nome.into() };
        let _ = writeln!(
            self.testo,
            "| {} | {} | {:.0} | {} | {} | {} | {} | {} | {} | {:.1}% / {:.1}% | {:.1} / {:.1} | {} | {} |",
            nome,
            if nel_giro { presentazione.as_str() } else { "-" },
            fps,
            if nel_giro { r4(&m.frame) } else { "-".into() },
            if nel_giro && m.frame.n > 0 { format!("{:.3}", m.frame.deviazione) } else { "-".into() },
            if nel_giro { r4(&m.count_present_vecchio) } else { "-".into() },
            if nel_giro { r(&m.count_present_recente) } else { "-".into() },
            if nel_giro && m.clic_present.n > 0 {
                format!("{} ({} clic)", r(&m.clic_present), m.clic_present.n)
            } else {
                "-".into()
            },
            if nel_giro && m.attesa.n > 0 {
                format!("{:.3} / {:.3}", m.attesa.mediana, m.lavoro.mediana)
            } else {
                "-".into()
            },
            cpu.tempo_ms / durata_ms * 100.0,
            cpu.cicli_ms / durata_ms * 100.0,
            sistema::Memoria::mb(mem.privata),
            sistema::Memoria::mb(mem.impegnata),
            if frame == 0 {
                format!("{alloc} in tutto")
            } else if nel_giro {
                let per = |x: u64| x as f64 / frame as f64;
                format!(
                    "{:.1} / {:.1} / {:.2}",
                    per(alloc),
                    per(app.alloc_wgpu - p.alloc_wgpu),
                    per(app.alloc_nostre - p.alloc_nostre)
                )
            } else {
                format!("{:.1}", alloc as f64 / frame as f64)
            },
            eventi,
        );
        // Il nome fra virgolette: contiene virgole.
        let _ = writeln!(
            self.csv_fasi,
            "\"{}\",{},{},{},{}",
            f.nome,
            p.qpc,
            ora,
            tempo::tick(1000.0),
            if self.non_valida { "no" } else { "si" }
        );
    }

    /// Controlla, a fine fase, che la fase abbia misurato davvero quello che dice il suo nome. Restituisce il
    /// motivo se non è così.
    fn verifica(
        &self,
        app: &App,
        f: Fase,
        p: &Partenza,
        frame: u64,
        (campioni, clic): (usize, usize),
        durata_ms: f64,
    ) -> Option<String> {
        let hwnd = self.hwnd.load(Ordering::Acquire) as isize;
        let iniettati = self.iniettati.load(Ordering::Relaxed) - p.iniettati;
        let simulati = app.ingresso.simulati.load(Ordering::Relaxed) - p.simulati;
        let attesi = (durata_ms * 0.9) as u64; // un movimento al millisecondo, con margine
        let mouse = || {
            if iniettati < attesi {
                Some(format!("mandati solo {iniettati} movimenti del mouse su {attesi} attesi"))
            } else if simulati * 10 < iniettati * 9 {
                Some(format!("il Raw Input ha visto {simulati} movimenti su {iniettati} mandati"))
            } else {
                None
            }
        };
        match f.tipo {
            Tipo::Avvio if durata_avvio(&sistema::tappe_memoria()).is_none() => {
                Some("il primo frame del menu non è stato presentato".into())
            }
            Tipo::Avvio => None,
            Tipo::Giro { vsync, limite_per_hz, pannello, suoni, scenario, clic_ms } => {
                // Clic attesi: uno ogni clic_ms, con lo stesso margine dei movimenti.
                let clic_attesi = (durata_ms * 0.9 / clic_ms as f64) as usize;
                let richiesti = app.suoni_richiesti().wrapping_sub(p.suoni_richiesti);
                let partiti = app.suoni_partiti().wrapping_sub(p.suoni_partiti);
                // Con i suoni: un clic ogni 250 ms, quindi almeno un suono al secondo, e il thread audio partito.
                let suoni_ok =
                    !suoni || (f64::from(richiesti) >= durata_ms / 1000.0 && app.suoni_partiti() > 0);
                if !suoni && richiesti > 0 {
                    Some(format!("{richiesti} suoni chiesti in una fase senza suoni"))
                } else if !suoni_ok {
                    Some(format!(
                        "suoni: {richiesti} chiesti, flusso audio partito {partiti} volte nella fase"
                    ))
                } else if app.stato != Stato::Giro {
                    Some(format!("a fine fase lo stato era {:?}, non il giro", app.stato))
                } else if !sistema::in_primo_piano(hwnd) {
                    Some("a fine fase la finestra non era in primo piano".into())
                } else if !sistema::cursore_bloccato(hwnd, 1) {
                    Some("il cursore di Windows non era bloccato al centro".into())
                } else if app.vsync() != vsync {
                    Some("la presentazione non era quella della fase".into())
                } else if app.config.limite_fps != (app.hz_schermo * limite_per_hz).round() as u32 {
                    Some("il limite di fps non era quello della fase".into())
                } else if app.scenario().id != scenario {
                    Some(format!("lo scenario era {}, non {scenario}", app.scenario().id))
                } else if app.pannello_visibile != pannello {
                    Some("il pannello F3 non era come la fase lo chiede".into())
                } else if clic_ms <= 10 && clic < clic_attesi {
                    Some(format!("misurati solo {clic} clic su {clic_attesi} attesi"))
                } else if frame == 0 || campioni == 0 {
                    Some("nessun frame del giro misurato".into())
                } else {
                    mouse()
                }
            }
            Tipo::Menu | Tipo::MenuMouse if app.stato != Stato::Menu => {
                Some(format!("a fine fase lo stato era {:?}, non il menu", app.stato))
            }
            Tipo::MenuMouse if !sistema::in_primo_piano(hwnd) => Some("finestra non in primo piano".into()),
            Tipo::MenuMouse if iniettati < attesi => {
                Some(format!("mandati solo {iniettati} movimenti alla finestra su {attesi} attesi"))
            }
            Tipo::MenuMouse if frame == 0 => Some("il menu non ha ridisegnato".into()),
            Tipo::MenuMouse if frame as f64 / (durata_ms / 1000.0) > app.fps_menu() * 1.05 => {
                Some(format!("il menu ha ridisegnato più di {:.0} volte al secondo", app.fps_menu()))
            }
            Tipo::MenuMouse => None,
            Tipo::Menu => None,
            Tipo::Riepilogo if !matches!(app.stato, Stato::Riepilogo(_)) => {
                Some(format!("a fine fase lo stato era {:?}, non il riepilogo", app.stato))
            }
            Tipo::Pausa if app.stato != Stato::Pausa => {
                Some(format!("a fine fase lo stato era {:?}, non la pausa", app.stato))
            }
            Tipo::Icona if !app.ridotta => Some("la finestra non era ridotta a icona".into()),
            Tipo::Pagina { quale, .. } if app.stato != Stato::Menu || app.home.pagina != quale.pagina() => {
                Some(format!(
                    "a fine fase lo stato era {:?} sulla pagina {:?}, non {:?}",
                    app.stato,
                    app.home.pagina,
                    quale.pagina()
                ))
            }
            Tipo::Pagina { mouse: true, .. } if !sistema::in_primo_piano(hwnd) => {
                Some("finestra non in primo piano".into())
            }
            Tipo::Pagina { mouse: true, .. } if iniettati < attesi => {
                Some(format!("mandati solo {iniettati} movimenti alla finestra su {attesi} attesi"))
            }
            Tipo::Pagina { mouse: true, .. } if frame == 0 => Some("la pagina non ha ridisegnato".into()),
            Tipo::Pagina { mouse: true, .. }
                if frame as f64 / (durata_ms / 1000.0) > app.fps_menu() * 1.05 =>
            {
                Some(format!("la pagina ha ridisegnato più di {:.0} volte al secondo", app.fps_menu()))
            }
            Tipo::Riepilogo | Tipo::Pausa | Tipo::Icona | Tipo::Pagina { .. } => None,
        }
    }

    /// Un passo del banco: dice `false` quando ha finito.
    pub fn passo(&mut self, app: &mut App) -> bool {
        if self.indice >= self.fasi.len() {
            return false; // finito: winit può chiamare ancora una volta prima di uscire
        }
        if app.grafica.is_none() {
            return true;
        }
        // Le fasi di giro ripartono se la finestra perde il primo piano (il giro va in pausa da solo).
        if self.partenza.is_none() {
            let hwnd = self.hwnd.load(Ordering::Acquire) as isize;
            // Il primo piano deve averlo visto anche winit (Focused), che decide se il giro si disegna.
            if !(sistema::in_primo_piano(hwnd) && app.in_primo_piano) {
                if self.attesa_primo_piano < 100 {
                    // Chiede il primo piano da sé (niente clic di chi guarda) e aspetta fino a 5 s.
                    if sistema::porta_in_primo_piano(hwnd) {
                        let nome = self.fasi[self.indice].nome;
                        let _ = writeln!(
                            self.note,
                            "- {nome}: la finestra non era in primo piano, l'ha preso il banco"
                        );
                        let _ = writeln!(self.note, "  (dopo {} ms)", self.attesa_primo_piano * 50);
                    }
                    self.attesa_primo_piano += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    return true;
                }
                // 5 s senza primo piano: la fase parte lo stesso, ma se è di giro la sua riga non vale.
                self.non_valida = matches!(self.fasi[self.indice].tipo, Tipo::Giro { .. });
            }
            let f = self.fasi[self.indice];
            self.entra(app, f);
            return true;
        }
        let f = self.fasi[self.indice];
        let p = self.partenza.take().expect("partenza");
        let trascorsi = tempo::ms(tempo::qpc() - p.qpc);
        // La fase dell'avvio finisce appena il primo frame del menu è presentato (al più 10 s).
        let aspetta_menu =
            matches!(f.tipo, Tipo::Avvio) && !sistema::menu_presentato() && trascorsi < 10_000.0;
        if trascorsi < f.secondi * 1000.0 || aspetta_menu {
            // In una fase di giro, se il giro è andato in pausa (primo piano perso) le misure sono falsate: la fase
            // riparte da capo, al massimo 3 volte; dopo, la riga si segna come non valida.
            if matches!(f.tipo, Tipo::Giro { .. }) && (app.stato == Stato::Pausa || !app.in_primo_piano) {
                if self.ripartenze < 3 {
                    self.ripartenze += 1;
                    let _ = writeln!(self.note, "- {}: primo piano perso, fase ripartita da capo", f.nome);
                    self.partenza = None;
                    self.attesa_primo_piano = 0;
                    self.non_valida = false;
                    return true;
                }
                self.non_valida = true;
            }
            self.partenza = Some(p);
            return true;
        }
        self.chiudi_fase(app, f, &p);
        self.indice += 1;
        self.ripartenze = 0;
        self.non_valida = false;
        if self.indice < self.fasi.len() {
            let f = self.fasi[self.indice];
            self.entra(app, f);
            return true;
        }
        self.ferma_mouse();
        self.fine.store(true, Ordering::Release);
        app.torna_al_menu();
        self.scrivi(app);
        false
    }

    fn scrivi(&self, app: &App) {
        let scheda = app.grafica.as_ref().map_or(String::new(), |g| {
            let s = &g.scheda;
            let driver = [s.driver.as_str(), s.driver_info.as_str()].join(" ");
            let driver = driver.trim();
            if driver.is_empty() {
                format!("{} ({:?})", s.name, s.backend)
            } else {
                format!("{} ({:?}, driver {driver})", s.name, s.backend)
            }
        });
        let dimensioni = app.grafica.as_ref().map_or((0, 0), |g| (g.config.width, g.config.height));
        let mut out = String::new();
        let _ = writeln!(out, "# aimpro --bench\n");
        let _ = writeln!(out, "- scheda video: {scheda}");
        let _ = writeln!(
            out,
            "- schermo: {}x{} a {:.2} Hz, schermo intero {}",
            dimensioni.0,
            dimensioni.1,
            app.hz_schermo,
            if app.config.schermo_intero_esclusivo { "esclusivo" } else { "senza bordi" }
        );
        let _ =
            writeln!(out, "- core logici: {}", std::thread::available_parallelism().map_or(0, |n| n.get()));
        let _ = writeln!(
            out,
            "- frequenza dei cicli CPU (calibrata): {:.0} MHz",
            sistema::cicli_per_ms() / 1000.0
        );
        let _ = writeln!(
            out,
            "- eventi simulati ricevuti dal Raw Input: {} (assoluti ignorati: {})",
            app.ingresso.simulati.load(Ordering::Relaxed),
            app.ingresso.assoluti.load(Ordering::Relaxed)
        );
        let _ = writeln!(out, "- durata totale: {:.1} s\n", tempo::ms(tempo::qpc() - self.avvio) / 1000.0);
        let _ = writeln!(
            out,
            "Tempi in ms, mediana / 99° percentile (frame time e count→present vecchio anche 99,9° e massimo). \
             CPU del processo sul tempo della fase (100% = un core intero), senza il thread del banco che simula il \
             mouse, in due modi: a tempo (GetProcessTimes, a scatti di 15,6 ms) / a cicli (convertiti con la \
             frequenza calibrata, più bassa del vero se il core rallenta). Allocazioni per frame: di tutto il \
             processo, poi quelle dentro wgpu e quelle del codice di aimpro fra get_current_texture e present. \
             Memoria a fine fase, in MB: set di lavoro privato (la colonna \"Memoria\" di Gestione attività) / \
             memoria impegnata privata. Attesa della swapchain (get_current_texture) e lavoro del frame (dalla \
             lettura del mouse al ritorno di present): mediane sugli ultimi 4096 frame della fase.\n"
        );
        let _ = writeln!(
            out,
            "| fase | presentazione | fps | frame time | jitter | count→present (vecchio) | count→present \
             (recente) | clic→present | attesa swapchain / lavoro del frame | CPU (tempo / cicli) | memoria MB (privata / impegnata) | allocazioni \
             per frame (processo / wgpu / aimpro) | eventi mouse |"
        );
        let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|---|---|---|---|");
        out.push_str(&self.testo);
        let _ = writeln!(
            out,
            "\nConsumi contro le soglie (misura / soglia; memoria = set di lavoro privato a fine fase, CPU a cicli in \
             % di un core, lavoro del frame = mediana, avvio = dalla creazione del processo al primo frame del menu \
             presentato): una fase oltre soglia è NON VALIDA.\n"
        );
        let _ = writeln!(out, "| fase | memoria MB | CPU % | lavoro del frame ms | avvio ms | esito |");
        let _ = writeln!(out, "|---|---|---|---|---|---|");
        out.push_str(&self.soglie);
        let _ = writeln!(
            out,
            "\nLe tappe dell'avvio: ms dall'inizio di main (e dalla tappa prima), memoria in MB (privata / \
             impegnata). Prima di main (caricamento dell'.exe e delle DLL, dalla creazione del processo): {} ms.\n",
            virgola(sistema::prima_di_main_ms(), 1)
        );
        let tappe = sistema::tappe_memoria();
        let mut prima = 0.0;
        for (t, (nome, ms)) in tappe.iter().zip(tempi_tappe(&tappe)) {
            let _ = writeln!(
                out,
                "- {nome}: {} ms (+{}), {:.1} / {:.1}",
                virgola(ms, 1),
                virgola(ms - prima, 1),
                sistema::Memoria::mb(t.memoria.privata),
                sistema::Memoria::mb(t.memoria.impegnata)
            );
            prima = ms;
        }
        if !self.note.is_empty() {
            let _ = writeln!(out, "\nNote:\n{}", self.note);
        }
        if let Some(cartella) = self.uscita.parent() {
            let _ = std::fs::create_dir_all(cartella);
        }
        let _ = std::fs::write(&self.uscita, &out);
        let _ = std::fs::write(self.uscita.with_extension("fasi.csv"), &self.csv_fasi);
        println!("{out}");
        println!("Scritto in {}", self.uscita.display());
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const S: Soglia = Soglia { memoria_mb: 70.0, cpu: Some(8.0), lavoro_ms: Some(0.3), avvio_ms: None };

    #[test]
    fn le_soglie_di_cpu_col_limite_valgono_solo_a_240_hz() {
        let giro = |limite_per_hz| Tipo::Giro {
            vsync: false,
            limite_per_hz,
            pannello: false,
            suoni: false,
            scenario: "1wall6targets-te",
            clic_ms: 250,
        };
        assert!(soglia_cpu_vale(&giro(2.0), 240.0));
        assert!(soglia_cpu_vale(&giro(1.0), 239.76));
        assert!(!soglia_cpu_vale(&giro(2.0), 360.0));
        assert!(!soglia_cpu_vale(&giro(1.0), 144.0));
        // Senza limite e fuori dal giro la soglia vale sempre.
        assert!(soglia_cpu_vale(&giro(0.0), 360.0));
        assert!(soglia_cpu_vale(&Tipo::Menu, 360.0));
    }

    #[test]
    fn sotto_le_soglie_la_fase_vale() {
        assert_eq!(oltre_soglia(S, 58.3, 4.2, Some(0.18), None), None);
        // Uguale alla soglia: vale ancora.
        assert_eq!(oltre_soglia(S, 70.0, 8.0, Some(0.3), None), None);
    }

    #[test]
    fn la_memoria_sopra_soglia_rende_la_fase_non_valida() {
        let motivo = oltre_soglia(S, 71.2, 4.2, Some(0.18), None).expect("sopra soglia");
        assert!(motivo.contains("memoria 71,2 MB oltre la soglia di 70 MB"), "{motivo}");
    }

    #[test]
    fn la_cpu_sopra_soglia_rende_la_fase_non_valida() {
        let motivo = oltre_soglia(S, 58.3, 9.5, Some(0.18), None).expect("sopra soglia");
        assert!(motivo.contains("CPU 9,5% di un core oltre la soglia del 8%"), "{motivo}");
    }

    #[test]
    fn il_lavoro_del_frame_sopra_soglia_rende_la_fase_non_valida() {
        let motivo = oltre_soglia(S, 58.3, 4.2, Some(0.41), None).expect("sopra soglia");
        assert!(motivo.contains("lavoro del frame 0,410 ms oltre la soglia di 0,300 ms"), "{motivo}");
    }

    #[test]
    fn piu_soglie_superate_finiscono_tutte_nel_motivo() {
        let motivo = oltre_soglia(S, 80.0, 20.0, Some(1.0), None).expect("sopra soglia");
        assert!(
            motivo.contains("memoria") && motivo.contains("CPU") && motivo.contains("lavoro"),
            "{motivo}"
        );
    }

    #[test]
    fn senza_soglia_di_cpu_o_di_lavoro_conta_solo_la_memoria() {
        let s = Soglia { memoria_mb: 70.0, cpu: None, lavoro_ms: None, avvio_ms: None };
        assert_eq!(oltre_soglia(s, 60.0, 99.0, Some(5.0), None), None);
        // Fuori dal giro il lavoro del frame non si misura: senza campioni non si controlla.
        assert_eq!(oltre_soglia(S, 60.0, 1.0, None, None), None);
    }

    #[test]
    fn ogni_fase_tranne_il_riscaldamento_ha_una_soglia_di_memoria() {
        let b = Banco::new(PathBuf::from("prova.md"), 15.0);
        for f in &b.fasi {
            match f.soglia {
                Some(s) => assert!(s.memoria_mb > 0.0, "{}", f.nome),
                None => assert_eq!(f.nome, "riscaldamento"),
            }
        }
        assert!(b.fasi.iter().any(|f| f.nome.starts_with("statistiche")));
        assert_eq!(b.fasi[0].nome, "avvio", "l'avvio si misura prima di tutto");
    }

    #[test]
    fn l_avvio_sopra_soglia_rende_la_fase_non_valida() {
        let s = Soglia { memoria_mb: 70.0, cpu: None, lavoro_ms: None, avvio_ms: Some(400.0) };
        assert_eq!(oltre_soglia(s, 60.0, 50.0, None, Some(399.0)), None);
        let motivo = oltre_soglia(s, 60.0, 50.0, None, Some(412.4)).expect("sopra soglia");
        assert!(motivo.contains("avvio 412 ms oltre la soglia di 400 ms"), "{motivo}");
    }

    #[test]
    fn i_tempi_dell_avvio_partono_dalla_prima_tappa() {
        let m = sistema::Memoria::default();
        let un_ms = tempo::tick(1.0);
        let tappe = [
            sistema::Tappa { nome: "avvio", memoria: m, qpc: 1000 },
            sistema::Tappa { nome: "finestra creata", memoria: m, qpc: 1000 + 30 * un_ms },
            sistema::Tappa { nome: sistema::PRIMO_MENU, memoria: m, qpc: 1000 + 250 * un_ms },
        ];
        let tempi = tempi_tappe(&tappe);
        assert_eq!(tempi[0], ("avvio", 0.0));
        assert!((tempi[1].1 - 30.0).abs() < 0.01, "{tempi:?}");
        let avvio = durata_avvio(&tappe).expect("menu presentato");
        assert!((avvio - 250.0).abs() < 0.01, "{avvio}");
        // Senza il primo frame del menu l'avvio non è finito.
        assert_eq!(durata_avvio(&tappe[..2]), None);
    }
}
