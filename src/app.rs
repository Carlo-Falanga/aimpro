//! Il programma: finestra, stati (menu, giro, pausa, riepilogo) e il ciclo dei frame.
//!
//! Consumi:
//! - nel giro il ciclo gira a vuoto (`ControlFlow::Poll`) e disegna il più spesso possibile, oppure al ritmo del
//!   vsync o del limite di fps;
//! - nel menu, in pausa e nel riepilogo non c'è ciclo: si ridisegna solo quando egui lo chiede (un clic, un tasto,
//!   un movimento del mouse sul pannello), con `ControlFlow::Wait`;
//! - finestra non in primo piano o ridotta a icona: il giro va in pausa e non si disegna niente.
//!
//! Il frame del giro (`frame_giro`): limite di fps (se c'è) → `get_current_texture` (qui aspetta la swapchain) →
//! i clic, ognuno valutato con la visuale del suo istante → il movimento letto all'ultimo momento → matrici →
//! disegno → `present`. Il pannello F3, se aperto, si ricalcola dopo `present`, fuori dal tratto fra mouse e
//! schermo. Nel frame il nostro codice non alloca.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::DVec3;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::monitor::{MonitorHandle, VideoModeHandle};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::aggiornamento::{self, Aggiornamento};
use crate::banco::Banco;
use crate::camera;
use crate::config::{self, Config};
use crate::giro::{Caso, Esito, Giro, Riepilogo};
use crate::grafica::{CorpoGpu, Grafica, MAX_CORPI, MAX_SFERE, Scena, SferaGpu, Sfere, StratoEgui};
use crate::home::{self, Home, InfoHome, Pagina};
use crate::ingresso::{Clic, Ingresso};
use crate::interfaccia::{self, Azione, InfoMenu};
use crate::latenza::{CAMPIONI_PANNELLO, Latenza, testo_pannello};
use crate::registro::Registro;
use crate::scenari::{self, Parametri, Scenario};
use crate::schermata_statistiche::Vista;
use crate::sensibilita::{Casuale, Variazione, fov_verticale, radianti_per_count, testo_variazione};
use crate::sistema;
use crate::statistiche::{Sintesi, Statistiche};
use crate::storico::{self, Confronto, GiroSalvato, Ora, Storico};
use crate::suoni::{Suoni, Suono};
use crate::tempo;

const OCCHIO: DVec3 = DVec3::new(0.0, 1.7, 0.0);
/// I frame al secondo, al massimo, nel menu, in pausa e nel riepilogo.
const FPS_MENU: f64 = 60.0;
/// Il lato massimo delle texture di egui, quindi la larghezza dell'atlante dei caratteri.
const LATO_ATLANTE: usize = 2048;
/// Il pannello della latenza nel giro si ricalcola 4 volte al secondo.
const AGGIORNA_PANNELLO_MS: f64 = 250.0;
/// Riprendi (in pausa) e Rigioca (nel riepilogo) non rispondono per questo tempo: un clic di troppo dal giro non li
/// preme.
pub const ATTESA_PULSANTI: Duration = Duration::from_millis(400);

/// Quanto manca perché i pulsanti di una schermata comparsa a `entrata` rispondano (zero: rispondono).
pub fn attesa_pulsanti(entrata: Option<Instant>, adesso: Instant) -> Duration {
    entrata.map_or(Duration::ZERO, |e| ATTESA_PULSANTI.saturating_sub(adesso.saturating_duration_since(e)))
}

/// Se Riprendi (in pausa, anche con Esc) e Rigioca (nel riepilogo) rispondono: dopo `ATTESA_PULSANTI`. Negli altri
/// stati non si aspetta: Gioca dalla home parte subito anche se `entrata` è rimasta dal riepilogo.
pub fn pulsanti_pronti(stato: Stato, entrata: Option<Instant>, adesso: Instant) -> bool {
    !matches!(stato, Stato::Pausa | Stato::Riepilogo(_)) || attesa_pulsanti(entrata, adesso).is_zero()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stato {
    Menu,
    Giro,
    Pausa,
    Riepilogo(Riepilogo),
}

/// Lo strato egui disegnato sopra il giro (pannello della latenza), ricalcolato ogni tanto.
struct PannelloGiro {
    primitive: Vec<egui::ClippedPrimitive>,
    schermo: egui_wgpu::ScreenDescriptor,
    prossimo: i64,
    nuove: bool,
}

pub struct App {
    pub config: Config,
    percorso_config: std::path::PathBuf,
    avviso: Option<String>,
    pub finestra: Option<Arc<Window>>,
    pub grafica: Option<Grafica>,
    egui_ctx: egui::Context,
    egui_stato: Option<egui_winit::State>,
    pub ingresso: Arc<Ingresso>,
    pub giro: Giro,
    /// Gli scenari (quelli di aimpro e quelli della cartella dell'utente, letti all'avvio) e gli avvisi dei file
    /// saltati.
    pub scenari: Vec<Scenario>,
    avvisi_scenari: Vec<String>,
    /// L'indice in `scenari` dello scenario del giro in corso (o dell'ultimo).
    scenario_giro: usize,
    /// Dimensione e velocità dei bersagli del giro in corso (o dell'ultimo): quelle che si salvano con lui.
    parametri_giro: Parametri,
    /// Quando sono comparsi la pausa o il riepilogo: i loro pulsanti rispondono dopo `ATTESA_PULSANTI`.
    entrata: Option<Instant>,
    /// La home: pagina e filtri della libreria; la pagina del frame prima, per ridisegnare quando cambia.
    pub home: Home,
    home_pagina_prima: Pagina,
    /// Tempi, distanze e overshoot dei bersagli del giro: la memoria è preparata qui, nel frame non alloca.
    registro: Registro,
    /// I giri salvati; il giro finito si aggiunge e si scrive in `fine_giro`. Si leggono in un thread partito
    /// all'avvio (`storico_in_arrivo`), così con migliaia di file la finestra non aspetta: vedi `storico()`.
    storico: Option<Storico>,
    /// La sintesi di ogni giro per la schermata Statistiche, letta insieme allo storico.
    statistiche: Statistiche,
    storico_in_arrivo: Option<std::thread::JoinHandle<(Storico, Statistiche)>>,
    /// Gli scenari letti dai file, in arrivo dal thread partito in `new`: li raccoglie `raccogli_scenari`.
    scenari_in_arrivo: Option<std::thread::JoinHandle<(Vec<Scenario>, Vec<String>)>>,
    /// Cosa si guarda nella schermata Statistiche.
    vista: Vista,
    /// Quando è partito aimpro: i giri da qui in poi sono la sessione.
    avvio_ms: i64,
    /// L'ultimo giro rispetto al record di prima (nel riepilogo); `None` col banco, che non salva i giri.
    confronto: Option<Confronto>,
    avviso_storico: Option<String>,
    pub latenza: Latenza,
    pub stato: Stato,
    imbardata: f64,
    beccheggio: f64,
    applicati: (i64, i64),
    /// Radianti per count della sensibilità scelta, senza la variazione a caso.
    rad_per_count: f64,
    /// Quelli in uso nel giro: orizzontale e verticale (col moltiplicatore e la variazione a caso).
    rad_x: f64,
    rad_y: f64,
    fov_y: f64,
    /// La sensibilità a caso del giro in corso.
    casuale: Casuale,
    /// La riga del riepilogo con la sensibilità usata nell'ultimo giro.
    sensibilita_usata: Option<String>,
    /// Il thread dei suoni; il frame gli lascia solo un contatore.
    suoni: Arc<Suoni>,
    /// Gira il banco. Si guarda questo e non `self.banco`, che mentre il banco fa un passo è fuori dall'app
    /// (`take`): da lì il banco chiama `inizia_giro`, `termina_giro` e `imposta_suoni_banco`.
    col_banco: bool,
    /// Col banco, se i suoni sono accesi lo decide lui (`imposta_suoni_banco`).
    suoni_banco: bool,
    /// Le comparse del giro già suonate (`Giro::comparse`).
    comparse_suonate: u32,
    /// I colpi della raffica già suonati (`Giro::spari`), e i bersagli abbattuti già passati al registro.
    spari_suonati: (u32, u32),
    abbattuti: u32,
    origine: i64,
    clic: [Clic; 256],
    pub pannello_visibile: bool,
    pannello: Option<PannelloGiro>,
    pub in_primo_piano: bool,
    pub ridotta: bool,
    attesa: tempo::Attesa,
    prossima_scadenza: i64,
    /// Il contatore degli fps del giro.
    fps: ContaFps,
    prossimo_ridisegno: Option<Instant>,
    /// Impostazioni cambiate e non ancora scritte: si scrivono a mouse rilasciato, non a ogni frame di un
    /// trascinamento.
    da_salvare: bool,
    /// Il testo del pannello F3 fuori dal giro, con il numero di frame misurati da cui viene.
    testo_pannello_menu: Option<((u64, u64), String)>,
    ultimo_frame_menu: Option<Instant>,
    /// Frame disegnati dall'avvio (giro e menu).
    pub frame_disegnati: u64,
    /// Allocazioni nel frame del giro, da `get_current_texture` al ritorno di `present`: quelle dentro wgpu e
    /// quelle del codice di aimpro. Il pannello F3 si prepara dopo e non entra in questi conti.
    pub alloc_wgpu: u64,
    pub alloc_nostre: u64,
    pub hz_schermo: f64,
    pub banco: Option<Banco>,
    /// Il controllo degli aggiornamenti e il download, nel loro thread; il menu ne mostra lo stato.
    aggiornamento: Arc<Aggiornamento>,
}

/// Carica in scheda video le texture nuove o cambiate di egui.
fn carica_texture(g: &mut Grafica, delta: &mut egui::TexturesDelta) {
    for (id, delte) in &delta.set {
        for d in delte {
            g.egui.update_texture(&g.device, &g.queue, *id, d);
        }
    }
    delta.set.clear();
}

/// Libera le texture che egui non usa più (dopo il disegno).
fn libera_texture(g: &mut Grafica, delta: &mut egui::TexturesDelta) {
    for id in delta.free.drain() {
        g.egui.free_texture(&id);
    }
}

fn modo_migliore(monitor: &MonitorHandle) -> Option<VideoModeHandle> {
    let dimensioni = monitor.size();
    monitor
        .video_modes()
        .filter(|m| m.size() == dimensioni)
        .max_by_key(|m| (m.refresh_rate_millihertz(), m.bit_depth()))
}

impl App {
    pub fn new(banco: Option<Banco>, proxy: EventLoopProxy<()>) -> Self {
        let col_banco = banco.is_some();
        let percorso_config = config::percorso_predefinito();
        let (mut config, avviso) = config::carica(&percorso_config);
        // Il banco misura il menu di sempre, la home, anche su un PC dove aimpro non è mai partito.
        config.primo_avvio_fatto |= banco.is_some();
        // Il banco non va in rete: niente che si mescoli alle sue misure. Il thread sveglia il menu con un evento.
        let aggiornamento = Aggiornamento::avvia(
            banco.is_none() && config.controlla_aggiornamenti,
            Box::new(move || {
                let _ = proxy.send_event(());
            }),
        );
        let egui_ctx = egui::Context::default();
        interfaccia::stile(&egui_ctx);
        // La sessione parte adesso, anche se i file dello storico finiscono di leggersi dopo.
        let avvio = storico::istante_ms();
        // Il banco li accende solo nella sua fase coi suoni.
        let suoni = Suoni::avvia(banco.is_none() && config.suoni, config.volume, &config.timbri.nomi());
        // Il banco usa solo gli scenari di aimpro: le sue misure non dipendono dai file di chi gioca.
        // I file degli scenari (anche mille, convertiti da KovaaK's) si leggono in un thread mentre si crea la
        // grafica: fino ad allora ci sono quelli di aimpro (`raccogli_scenari`).
        let (scenari, avvisi_scenari) =
            (if banco.is_some() { scenari::del_banco() } else { scenari::di_aimpro() }, Vec::new());
        let scenari_in_arrivo =
            banco.is_none().then(|| std::thread::spawn(|| scenari::carica(&scenari::cartella_predefinita())));
        let regole = scenari[0].regole;
        let scenario_statistiche = config.scenario.clone();
        let mut app = App {
            config,
            percorso_config,
            avviso,
            finestra: None,
            grafica: None,
            egui_ctx,
            egui_stato: None,
            ingresso: Ingresso::avvia(),
            giro: Giro::new(OCCHIO, Caso::new(tempo::qpc() as u64), regole),
            scenari,
            avvisi_scenari,
            scenario_giro: 0,
            parametri_giro: Parametri::STANDARD,
            entrata: None,
            home: Home::default(),
            home_pagina_prima: Pagina::Home,
            registro: Registro::new(OCCHIO),
            // Il banco non usa lo storico: niente lettura che si mescoli alle sue misure. La home ne ha uno vuoto.
            storico: banco.is_some().then(Storico::vuoto),
            statistiche: Statistiche::default(),
            storico_in_arrivo: banco.is_none().then(|| std::thread::spawn(carica_storico)),
            scenari_in_arrivo,
            vista: Vista::di(scenario_statistiche),
            avvio_ms: avvio,
            confronto: None,
            avviso_storico: None,
            latenza: Latenza::new(),
            stato: Stato::Menu,
            imbardata: 0.0,
            beccheggio: 0.0,
            applicati: (0, 0),
            rad_per_count: 0.0,
            rad_x: 0.0,
            rad_y: 0.0,
            fov_y: 1.0,
            casuale: Casuale::new(tempo::qpc() as u64 ^ 0x9E37_79B9_7F4A_7C15),
            sensibilita_usata: None,
            suoni,
            col_banco,
            suoni_banco: false,
            comparse_suonate: 0,
            spari_suonati: (0, 0),
            abbattuti: 0,
            origine: tempo::qpc(),
            clic: [Clic::default(); 256],
            pannello_visibile: false,
            pannello: None,
            in_primo_piano: true,
            ridotta: false,
            attesa: tempo::Attesa::new(),
            prossima_scadenza: 0,
            fps: ContaFps::default(),
            prossimo_ridisegno: None,
            da_salvare: false,
            testo_pannello_menu: None,
            ultimo_frame_menu: None,
            frame_disegnati: 0,
            alloc_wgpu: 0,
            alloc_nostre: 0,
            hz_schermo: 0.0,
            banco,
            aggiornamento,
        };
        app.applica_config();
        app
    }

    fn applica_config(&mut self) {
        self.rad_per_count = radianti_per_count(self.config.gioco, self.config.sensibilita, self.config.dpi);
        self.imposta_fattore(self.casuale.fattore);
        self.fov_y = fov_verticale(self.config.gioco, self.config.fov);
        if let Some(g) = self.grafica.as_mut() {
            g.imposta_vsync(self.config.vsync);
            g.imposta_aspetto(
                self.config.mirino,
                self.config.bersagli,
                self.config.colori_stanza(),
                self.config.antialiasing,
            );
        }
        if self.col_banco {
            self.suoni.imposta(self.suoni_banco, 50.0);
            self.suoni.scegli(&crate::config::Timbri::default().nomi());
        } else {
            self.suoni.imposta(self.config.suoni, self.config.volume);
            self.suoni.scegli(&self.config.timbri.nomi());
        }
        self.prossima_scadenza = 0;
        self.fps = ContaFps::default();
    }

    /// La sensibilità in uso: quella scelta per il fattore a caso, e in verticale per il moltiplicatore.
    fn imposta_fattore(&mut self, fattore: f64) {
        self.rad_x = self.rad_per_count * fattore;
        self.rad_y = self.rad_x * self.config.moltiplicatore_y;
    }

    /// La variazione a caso: il banco non la usa (misura sempre la stessa visuale).
    fn variazione(&self) -> Variazione {
        if self.col_banco { Variazione::default() } else { self.config.variazione }
    }

    /// Il banco accende i suoni solo nella sua fase coi suoni.
    pub fn imposta_suoni_banco(&mut self, accesi: bool) {
        self.suoni_banco = accesi;
        self.applica_config();
    }

    pub fn suoni_richiesti(&self) -> u32 {
        self.suoni.richieste_totali()
    }

    pub fn suoni_partiti(&self) -> u32 {
        self.suoni.suonati.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn salva_config(&mut self) {
        self.da_salvare = false;
        if self.col_banco {
            return; // il banco cambia vsync e limite solo per sé
        }
        match config::salva(&self.percorso_config, &self.config) {
            Ok(()) => self.avviso = None,
            Err(e) => self.avviso = Some(format!("impostazioni non salvate: {e}")),
        }
    }

    fn salva_se_serve(&mut self) {
        if self.da_salvare {
            self.salva_config();
        }
    }

    /// I clic rimasti in coda da prima (fra una pausa e la ripresa) non contano.
    fn scarta_clic(&mut self) {
        let _ = self.ingresso.prendi_clic(&mut self.clic);
    }

    fn ms(&self, q: i64) -> f64 {
        tempo::ms(q - self.origine)
    }

    /// Chiede un frame del menu. Non disegna subito: lo fa `about_to_wait`, al massimo 60 volte al secondo, così un
    /// mouse a 1000 Hz sopra il menu non diventa 1000 frame al secondo.
    fn ridisegna(&mut self) {
        let ora = Instant::now();
        self.prossimo_ridisegno = Some(self.prossimo_ridisegno.map_or(ora, |t| t.min(ora)));
    }

    /// Col banco: le statistiche di giri sintetici di scatto in memoria (lo storico del banco è vuoto e non si scrive),
    /// così le fasi delle statistiche misurano una pagina piena; la pagina si apre su scatto, qualunque scenario abbia
    /// giocato l'ultima fase.
    pub fn prepara_statistiche_banco(&mut self) {
        if !self.col_banco {
            return;
        }
        self.scegli_scenario(storico::PREDEFINITO);
        if self.statistiche.conta_per_scenario().is_empty() {
            self.statistiche = Statistiche::del_banco(storico::PREDEFINITO, storico::istante_ms());
        }
    }

    /// Quanti frame al secondo, al massimo, fuori dal giro: 60 (scelta di Carlo, 22/11), o la frequenza dello
    /// schermo se è più bassa. Il menu non è il giro: più frame consumano CPU senza servire a niente.
    pub fn fps_menu(&self) -> f64 {
        if self.hz_schermo > 0.0 { self.hz_schermo.min(FPS_MENU) } else { FPS_MENU }
    }

    /// Il tempo minimo fra due frame del menu.
    fn intervallo_menu(&self) -> Duration {
        Duration::from_secs_f64(1.0 / self.fps_menu())
    }

    /// Nel giro il cursore di Windows è nascosto e fermo al centro della finestra; fuori è libero.
    fn cursore_di_gioco(&self, gioco: bool) {
        // Entra ed esce dal giro sempre da qui: la rete dell'aggiornamento si ferma finché si gioca.
        aggiornamento::nel_giro(gioco);
        if let Some(f) = &self.finestra {
            f.set_cursor_visible(!gioco);
            let _ = f.set_cursor_grab(if gioco { CursorGrabMode::Confined } else { CursorGrabMode::None });
            if gioco {
                sistema::blocca_cursore(sistema::hwnd_di(f), 1);
            } else {
                sistema::libera_cursore();
            }
        }
    }

    fn rilegge_base(&mut self) {
        let l = self.ingresso.leggi();
        self.applicati = (l.dx, l.dy);
    }

    /// L'indice dello scenario scelto nel menu (il primo della libreria se l'id non c'è più).
    fn indice_scenario(&self) -> usize {
        self.scenari.iter().position(|s| s.id == self.config.scenario).unwrap_or(0)
    }

    pub fn scenario(&self) -> &Scenario {
        &self.scenari[self.scenario_giro.min(self.scenari.len() - 1)]
    }

    /// Prende gli scenari letti dal thread di `new` (aspetta, se non ha finito). Si chiama appena c'è la grafica,
    /// prima di qualunque giro: lo scenario scelto si ritrova per id, quindi gli indici non cambiano sotto un giro.
    fn raccogli_scenari(&mut self) {
        if let Some((scenari, avvisi)) = self.scenari_in_arrivo.take().and_then(|t| t.join().ok()) {
            self.scenari = scenari;
            self.avvisi_scenari = avvisi;
        }
    }

    /// Sceglie lo scenario (lo usa il banco); dice se c'è.
    pub fn scegli_scenario(&mut self, id: &str) -> bool {
        let c = self.scenari.iter().any(|s| s.id == id);
        if c {
            self.config.scenario = id.to_string();
        }
        c
    }

    /// Il giro parte col conto alla rovescia; `salta_conto` lo fa partire subito (spazio, o il banco).
    pub fn inizia_giro(&mut self) {
        self.salva_se_serve();
        self.ingresso.imposta_attivo(true);
        self.rilegge_base();
        self.scarta_clic();
        self.imbardata = 0.0;
        self.beccheggio = 0.0;
        // Il giro nuovo si prepara qui, fuori dal frame: le sue sfere stanno in un vettore fisso, niente allocazioni.
        self.scenario_giro = self.indice_scenario();
        self.parametri_giro =
            self.scenari[self.scenario_giro].regole.parametri_che_valgono(self.config.parametri());
        let mut regole = self.scenari[self.scenario_giro].regole.con(self.parametri_giro);
        // La durata è quella delle impostazioni, per tutti gli scenari.
        regole.durata_ms = self.config.durata_s * 1000.0;
        self.giro = Giro::new(regole.stanza.occhio_mondo(), Caso::new(tempo::qpc() as u64), regole);
        // La stanza dello scenario: il buffer si rifà qui, fuori dal frame, solo se cambia.
        if let Some(g) = self.grafica.as_mut() {
            g.imposta_stanza(regole.stanza);
        }
        let v = self.variazione();
        let fattore = self.casuale.inizia(&v);
        self.imposta_fattore(fattore);
        self.sensibilita_usata = None;
        self.comparse_suonate = 0;
        self.spari_suonati = (0, 0);
        self.abbattuti = 0;
        self.giro.inizia(self.ms(tempo::qpc()));
        self.registro.inizia(&self.giro, camera::avanti(self.imbardata, self.beccheggio));
        self.latenza.azzera();
        self.prossima_scadenza = 0;
        self.stato = Stato::Giro;
        self.entrata = None;
        self.cursore_di_gioco(true);
    }

    /// R: il giro in corso (o in pausa) si butta senza salvarlo e ne parte uno nuovo dello stesso scenario; dal
    /// riepilogo parte subito il prossimo. È un tasto voluto, non un clic di troppo: niente attesa dei pulsanti.
    pub fn ricomincia(&mut self) {
        if matches!(self.stato, Stato::Giro | Stato::Pausa | Stato::Riepilogo(_)) {
            self.giro.annulla();
            self.inizia_giro();
        }
    }

    pub fn salta_conto(&mut self) {
        if self.stato == Stato::Giro {
            self.giro.salta_conto(self.ms(tempo::qpc()));
        }
    }

    pub fn pausa(&mut self) {
        if self.stato != Stato::Giro {
            return;
        }
        self.ingresso.imposta_attivo(false);
        self.giro.pausa(self.ms(tempo::qpc()));
        self.stato = Stato::Pausa;
        self.entrata = Some(Instant::now());
        self.cursore_di_gioco(false);
        self.ridisegna();
    }

    pub fn riprendi(&mut self) {
        if self.stato != Stato::Pausa || !pulsanti_pronti(self.stato, self.entrata, Instant::now()) {
            return;
        }
        self.ingresso.imposta_attivo(true);
        self.rilegge_base();
        self.scarta_clic();
        self.latenza.riparti();
        self.giro.riprendi(self.ms(tempo::qpc()));
        self.prossima_scadenza = 0;
        self.stato = Stato::Giro;
        self.cursore_di_gioco(true);
    }

    pub fn torna_al_menu(&mut self) {
        self.ingresso.imposta_attivo(false);
        self.giro.annulla();
        self.stato = Stato::Menu;
        self.cursore_di_gioco(false);
        self.ridisegna();
    }

    /// Chiude il giro in corso e mostra il riepilogo (lo usa il banco).
    pub fn termina_giro(&mut self) {
        if matches!(self.stato, Stato::Giro | Stato::Pausa) {
            self.fine_giro();
        }
    }

    pub fn mostra_pannello(&mut self, visibile: bool) {
        if self.pannello_visibile != visibile {
            self.pannello_visibile = visibile;
            self.pannello = None;
            self.ridisegna();
        }
    }

    fn fine_giro(&mut self) {
        self.ingresso.imposta_attivo(false);
        let r = self.giro.riepilogo();
        self.sensibilita_usata = testo_variazione(&self.casuale, self.config.gioco, self.config.sensibilita);
        self.salva_giro(&r);
        if !self.col_banco {
            let id = self.scenario().id.clone();
            self.home.giro_finito(&id);
        }
        self.stato = Stato::Riepilogo(r);
        self.entrata = Some(Instant::now());
        self.cursore_di_gioco(false);
        self.ridisegna();
    }

    /// Il giro finito va nello storico: dopo il present dell'ultimo frame, fuori dal tratto fra mouse e schermo.
    /// Il banco non salva: i suoi giri sono tagliati a metà e lo storico è di chi gioca.
    fn salva_giro(&mut self, r: &Riepilogo) {
        self.confronto = None;
        self.avviso_storico = None;
        if self.col_banco {
            return;
        }
        let ora = Ora::adesso();
        let id = self.scenario().id.clone();
        let mut g = GiroSalvato::nuovo(
            &id,
            self.giro.durata_ms() / 1000.0,
            r,
            &self.registro,
            &self.config,
            self.parametri_giro,
            ora,
            storico::istante_ms(),
        );
        // Con la sensibilità a caso il giro si salva con quella usata e non fa record.
        g.impostazioni = g.impostazioni.clone().con_a_caso(&self.config, &self.casuale);
        let mut sintesi = Sintesi::da_giro(&g, None);
        let (confronto, scritto) = self.storico().aggiungi(g, ora);
        self.confronto = Some(confronto);
        match scritto {
            Ok(p) => sintesi.percorso = Some(p),
            Err(e) => self.avviso_storico = Some(format!("giro non salvato nello storico: {e}")),
        }
        self.statistiche.aggiungi(sintesi);
    }

    /// Lo storico letto dal thread partito all'avvio; se non ha ancora finito, lo aspetta.
    fn storico(&mut self) -> &mut Storico {
        if self.storico.is_none() {
            let (s, st) =
                self.storico_in_arrivo.take().and_then(|t| t.join().ok()).unwrap_or_else(carica_storico);
            self.statistiche = st;
            self.storico = Some(s);
        }
        self.storico.as_mut().expect("storico appena caricato")
    }

    /// Applica i count fino ai totali `(dx, dy)`.
    #[inline]
    fn applica(&mut self, dx: i64, dy: i64) {
        let (ddx, ddy) = (dx - self.applicati.0, dy - self.applicati.1);
        (self.imbardata, self.beccheggio) =
            camera::ruota(self.imbardata, self.beccheggio, ddx, ddy, self.rad_x, self.rad_y);
        self.applicati = (dx, dy);
    }

    /// Le sfere del giro per lo shader: i tratti di moto, non le posizioni (il centro lo calcola lo shader). `avanti` è
    /// la visuale del frame: la sfera che guarda prende il colore "guardato".
    fn sfere(&self, tempo_ms: f64, avanti: DVec3) -> Sfere {
        let g = &self.giro;
        let r = &g.regole;
        let mut dati = [SferaGpu::default(); MAX_SFERE];
        let n = g.n_sfere().min(MAX_SFERE);
        for (i, d) in dati.iter_mut().enumerate().take(n) {
            let m = g.tratto(i);
            *d = SferaGpu {
                moto: [m.imbardata as f32, m.beccheggio as f32, m.v_imbardata as f32, m.v_beccheggio as f32],
                altro: [
                    (m.t0 / 1000.0) as f32,
                    r.raggio as f32,
                    r.distanza_shader() as f32,
                    (g.comparsa(i) / 1000.0) as f32,
                ],
            };
        }
        // I corpi degli scenari di KovaaK's: il tratto in corso e la forma di ognuno.
        let mut corpi = [CorpoGpu::default(); MAX_CORPI];
        let mut n_corpi = 0;
        if let Some(k) = &g.k {
            n_corpi = k.n() as u32;
            for (i, c) in corpi.iter_mut().enumerate().take(k.n()) {
                let b = &k.bersagli[i];
                let tr = b.corpo.tratto;
                let s = k.k.profili[b.profilo].sagoma;
                let forma = match s.forma {
                    crate::bersagli::Forma::Ellissoide => 0.0,
                    crate::bersagli::Forma::Cilindro => 1.0,
                    crate::bersagli::Forma::Scatola => 2.0,
                    crate::bersagli::Forma::Capsula => 3.0,
                };
                *c = CorpoGpu {
                    a: [tr.t0 as f32, tr.p0.x as f32, tr.p0.y as f32, tr.p0.z as f32],
                    b: [tr.v0.x as f32, tr.v0.y as f32, tr.v0.z as f32, tr.acc as f32],
                    c: [
                        tr.voluta.x as f32,
                        tr.voluta.y as f32,
                        tr.g as f32,
                        if b.attivo { b.comparsa as f32 } else { 1.0e9 },
                    ],
                    d: [forma, s.altezza as f32, s.raggio as f32, s.testa as f32],
                    e: [s.testa_su as f32, k.k.tempo as f32, 0.0, 0.0],
                };
            }
        }
        Sfere {
            dati,
            n: n as u32,
            zona: [
                -r.imbardata_max as f32,
                r.imbardata_max as f32,
                r.beccheggio_min as f32,
                r.beccheggio_max as f32,
            ],
            tempo_s: (g.tempo_di_gioco(tempo_ms) / 1000.0) as f32,
            guardata: g.guarda(avanti).map(|i| i as u32),
            sparando: g.sparando(),
            corpi,
            n_corpi,
        }
    }

    fn scena(&self, tempo_ms: f64, nel_giro: bool) -> Scena {
        let proporzione = self.grafica.as_ref().map_or(16.0 / 9.0, Grafica::proporzione);
        let avanti = camera::avanti(self.imbardata, self.beccheggio);
        let destra = camera::destra(self.imbardata);
        let restante = self.giro.restante_ms(tempo_ms);
        // In pausa il conto alla rovescia non si vede: sopra c'è il riquadro della pausa.
        let conto = if nel_giro && self.stato == Stato::Giro { self.giro.conto(tempo_ms) } else { None };
        Scena {
            vp: camera::vista_proiezione(
                self.giro.occhio(),
                self.imbardata,
                self.beccheggio,
                self.fov_y,
                proporzione,
            ),
            occhio: self.giro.occhio(),
            destra,
            su: destra.cross(avanti),
            // Durante il conto alla rovescia le sfere non si vedono: compaiono quando il giro parte.
            sfere: (nel_giro && self.giro.conto(tempo_ms).is_none()).then(|| self.sfere(tempo_ms, avanti)),
            tempo: nel_giro
                .then(|| ((restante / 1000.0).ceil() as u32, (restante / self.giro.durata_ms()) as f32)),
            conto,
            dal_vivo: (nel_giro && self.config.punteggio_dal_vivo).then(|| self.giro.dal_vivo(tempo_ms)),
            // Prima della prima misura niente numero (non "0 FPS").
            fps: (nel_giro && self.config.mostra_fps && self.fps.mostrati > 0).then_some(self.fps.mostrati),
        }
    }

    /// I bersagli abbattuti dalla raffica non ancora nel registro, uno per uno (anche due nello stesso frame).
    fn registra_abbattuti(&mut self, d: glam::DVec3) {
        while self.abbattuti < self.giro.colpi {
            self.abbattuti += 1;
            self.registro.clic(&self.giro, Esito::Colpo, d);
        }
    }

    /// Un frame del giro. Il nostro codice qui non alloca (il pannello F3, se aperto, si prepara dopo il present).
    pub fn frame_giro(&mut self) {
        let mut inizio = tempo::qpc();
        if self.config.limite_fps > 0 && !self.config.vsync {
            let periodo = tempo::tick(1000.0 / f64::from(self.config.limite_fps));
            if self.prossima_scadenza == 0 || inizio - self.prossima_scadenza > periodo {
                self.prossima_scadenza = inizio;
            } else {
                self.attesa.fino_a(self.prossima_scadenza);
                inizio = tempo::qpc();
            }
            self.prossima_scadenza += periodo;
        }
        let a0 = crate::allocazioni::totale();
        self.fps.frame(inizio);
        self.latenza.inizio_frame(inizio);
        let Some(frame) = self.grafica.as_mut().and_then(Grafica::acquisisci) else {
            return;
        };
        let a1 = crate::allocazioni::totale();
        let acquisito = tempo::qpc();

        // Il mouse all'ultimo momento: prima i clic (con la visuale del loro istante), poi il movimento.
        let n = self.ingresso.prendi_clic(&mut self.clic);
        let lettura = self.ingresso.leggi();
        let letto = tempo::qpc();
        // La sensibilità a caso "ogni N secondi" cambia sui secondi di gioco (la pausa non conta).
        if self.casuale.attiva() {
            let v = self.config.variazione;
            let durata = self.giro.durata_ms();
            let giocati = (durata - self.giro.restante_ms(self.ms(letto))) / 1000.0;
            if let Some(f) = self.casuale.aggiorna(&v, giocati, durata / 1000.0) {
                self.imposta_fattore(f);
            }
        }
        let mut primo_clic = 0;
        for i in 0..n {
            let c = self.clic[i];
            self.applica(c.dx, c.dy);
            let d = camera::avanti(self.imbardata, self.beccheggio);
            let t = self.ms(c.qpc);
            let esito = self.giro.tasto(t, c.giu, d);
            if self.giro.regole.raffica() && self.giro.colpi != self.abbattuti {
                // Il primo colpo della raffica ha abbattuto una sfera: va nel registro subito, prima che la sfera
                // rinata altrove conti come un overshoot.
                self.registra_abbattuti(d);
            } else if c.giu {
                self.registro.clic(&self.giro, esito, d);
            }
            if c.giu {
                // I suoni: un contatore atomico per il thread audio, niente attese.
                match esito {
                    Esito::Colpo | Esito::Danno => {
                        self.suoni.suona(Suono::Sparo);
                        self.suoni.suona(Suono::Colpo);
                    }
                    Esito::Errore => {
                        self.suoni.suona(Suono::Sparo);
                        self.suoni.suona(Suono::Errore);
                    }
                    Esito::Ignorato => {}
                }
            }
            if primo_clic == 0 && esito != Esito::Ignorato {
                primo_clic = c.qpc;
            }
        }
        self.applica(lettura.dx, lettura.dy);
        let adesso = self.ms(letto);
        let d = camera::avanti(self.imbardata, self.beccheggio);
        // Le sfere all'istante della lettura, poi il tracking fino a lì con la visuale appena letta.
        self.giro.avanza(adesso);
        // Il suono di comparsa quando una sfera si vede davvero: dopo il conto alla rovescia, dopo l'attesa degli
        // scenari di reazione, o subito dopo un colpo.
        if self.giro.comparse() != self.comparse_suonate {
            self.comparse_suonate = self.giro.comparse();
            self.suoni.suona(Suono::Comparsa);
        }
        self.giro.traccia(adesso, d);
        // La raffica (tracking e bersagli con vita): un suono per frame al più, anche se ne sono scaduti due.
        let (sparati, a_segno) = self.giro.spari();
        if sparati != self.spari_suonati.0 {
            self.suoni.suona(Suono::Raffica);
        }
        if a_segno != self.spari_suonati.1 {
            self.suoni.suona(Suono::Colpo);
        }
        self.spari_suonati = (sparati, a_segno);
        // Un bersaglio abbattuto dalla raffica va nel registro come un colpo a clic.
        if self.giro.regole.raffica() && self.giro.colpi != self.abbattuti {
            self.registra_abbattuti(d);
        }
        self.registro.osserva(&self.giro, d);
        let finito = self.giro.aggiorna(adesso);
        let scena = self.scena(adesso, true);
        let strato = self.pannello.as_ref().filter(|_| self.pannello_visibile).map(|p| StratoEgui {
            primitive: &p.primitive,
            schermo: &p.schermo,
            nuove: p.nuove,
        });
        if let Some(g) = self.grafica.as_mut() {
            let a3 = crate::allocazioni::totale();
            g.disegna(frame, Some(&scena), strato);
            let a4 = crate::allocazioni::totale();
            // Le allocazioni dentro wgpu (acquisizione, encoder, submit, present) e le nostre, contate a parte.
            self.alloc_wgpu += (a1 - a0) + (a4 - a3);
            self.alloc_nostre += a3 - a1;
        }
        if let Some(p) = self.pannello.as_mut() {
            p.nuove = false;
        }
        let presentato = tempo::qpc();
        self.frame_disegnati += 1;
        self.latenza.fine_frame(presentato, acquisito, letto, lettura.primo, lettura.ultimo, primo_clic);
        // Il pannello si prepara qui, dopo il present: si vedrà nel frame dopo, e il suo costo non sta fra la
        // lettura del mouse e lo schermo.
        self.prepara_pannello_giro(presentato);
        static PRIMO_GIRO: std::sync::Once = std::sync::Once::new();
        PRIMO_GIRO.call_once(|| sistema::segna_memoria("primo frame del giro"));
        if finito {
            self.fine_giro();
        }
    }

    fn prepara_pannello_giro(&mut self, ora: i64) {
        if !self.pannello_visibile {
            return;
        }
        if self.pannello.as_ref().is_some_and(|p| ora < p.prossimo) {
            return;
        }
        let presentazione =
            self.grafica.as_ref().map_or(String::new(), |g| format!("{:?}", g.presentazione()));
        let misure = self.latenza.misure_recenti(CAMPIONI_PANNELLO);
        let testo = testo_pannello(&misure, &presentazione, self.config.limite_fps, &self.riga_ingresso());
        let (Some(finestra), Some(stato)) = (self.finestra.clone(), self.egui_stato.as_mut()) else {
            return;
        };
        let input = stato.take_egui_input(&finestra);
        let mut uscita = self.egui_ctx.run_ui(input, |ui| interfaccia::pannello_latenza(ui, &testo));
        let Some(g) = self.grafica.as_mut() else {
            uscita.textures_delta.clear();
            return;
        };
        carica_texture(g, &mut uscita.textures_delta);
        libera_texture(g, &mut uscita.textures_delta);
        let primitive = self.egui_ctx.tessellate(uscita.shapes, uscita.pixels_per_point);
        let schermo = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [g.config.width, g.config.height],
            pixels_per_point: uscita.pixels_per_point,
        };
        self.pannello = Some(PannelloGiro {
            primitive,
            schermo,
            prossimo: ora + tempo::tick(AGGIORNA_PANNELLO_MS),
            nuove: true,
        });
    }

    fn riga_ingresso(&self) -> String {
        format!(
            "eventi mouse      {} (simulati {}, assoluti ignorati {})\n",
            self.ingresso.eventi.load(std::sync::atomic::Ordering::Relaxed),
            self.ingresso.simulati.load(std::sync::atomic::Ordering::Relaxed),
            self.ingresso.assoluti.load(std::sync::atomic::Ordering::Relaxed),
        )
    }

    /// Un frame fuori dal giro: la stanza ferma e i pannelli di egui. Solo quando serve.
    fn frame_menu(&mut self) {
        self.ultimo_frame_menu = Some(Instant::now());
        let (Some(finestra), Some(stato)) = (self.finestra.clone(), self.egui_stato.as_mut()) else {
            return;
        };
        let input = stato.take_egui_input(&finestra);
        let mut cfg = self.config.clone();
        let stato_ora = self.stato;
        let restanti = (self.giro.restante_ms(self.ms(tempo::qpc())) / 1000.0).ceil() as u32;
        let presentazione =
            self.grafica.as_ref().map_or(String::new(), |g| format!("{:?}", g.presentazione()));
        let avviso = self.avviso.clone();
        let (confronto, avviso_storico) = (self.confronto, self.avviso_storico.clone());
        let sensibilita_usata = self.sensibilita_usata.clone();
        if stato_ora == Stato::Menu {
            // Le statistiche aspettano lo storico; le altre pagine lo usano appena il thread ha finito.
            let pronto = self.storico_in_arrivo.as_ref().is_none_or(|t| t.is_finished());
            if self.home.pagina == Pagina::Statistiche || pronto {
                self.storico();
            }
        }
        let storico = self.storico.as_ref();
        let mut home = std::mem::take(&mut self.home);
        let (adesso_ms, avvio_ms) = (storico::istante_ms(), self.avvio_ms);
        // Fuori dal giro le misure non cambiano: il testo si ricalcola solo se ci sono frame nuovi.
        let pannello = if self.pannello_visibile {
            let n = self.latenza.versione();
            if self.testo_pannello_menu.as_ref().is_none_or(|(m, _)| *m != n) {
                let m = self.latenza.misure_recenti(CAMPIONI_PANNELLO);
                let t = testo_pannello(&m, &presentazione, self.config.limite_fps, "");
                self.testo_pannello_menu = Some((n, t));
            }
            self.testo_pannello_menu.as_ref().map(|(_, t)| t.clone())
        } else {
            None
        };
        let stato_aggiornamento = self.aggiornamento.stato();
        let attesa = attesa_pulsanti(self.entrata, Instant::now());
        let scenari = &self.scenari;
        let scenario = &self.scenari[self.scenario_giro.min(self.scenari.len() - 1)];

        let mut azione = Azione::Nessuna;
        let mut uscita = self.egui_ctx.run_ui(input, |ui| {
            azione = match stato_ora {
                Stato::Menu if !cfg.primo_avvio_fatto => home::benvenuto(ui, &mut cfg),
                Stato::Menu => home::home(
                    ui,
                    &mut home,
                    &mut cfg,
                    &mut self.vista,
                    &InfoHome {
                        menu: InfoMenu {
                            avviso: avviso.as_deref(),
                            build: self.aggiornamento.attuale(),
                            aggiornamento: &stato_aggiornamento,
                            hz_schermo: interfaccia::hz_intero(self.hz_schermo),
                            audio_guasto: self.suoni.guasto.load(std::sync::atomic::Ordering::Acquire),
                            scenari,
                            avvisi_scenari: &self.avvisi_scenari,
                        },
                        storico,
                        statistiche: &self.statistiche,
                        adesso_ms,
                        avvio_ms,
                    },
                ),
                Stato::Pausa => interfaccia::pausa(ui, restanti, attesa),
                Stato::Riepilogo(r) => interfaccia::riepilogo(
                    ui,
                    &r,
                    &interfaccia::InfoRiepilogo {
                        scenario,
                        // I parametri del giro appena finito: quelli salvati con lui.
                        parametri: self.parametri_giro,
                        confronto: confronto.as_ref(),
                        avviso: avviso_storico.as_deref(),
                        sensibilita_usata: sensibilita_usata.as_deref(),
                        attesa,
                        playlist: home.in_corso.as_ref().map(|g| {
                            (
                                g.playlist.nome.as_str(),
                                g.fatti.iter().sum::<u32>(),
                                g.playlist.giri(),
                                g.attuale().map(|id| {
                                    scenari.iter().find(|s| s.id == id).map_or(id, |s| s.nome.as_str())
                                }),
                            )
                        }),
                    },
                ),
                Stato::Giro => Azione::Nessuna,
            };
            if let Some(t) = &pannello {
                interfaccia::pannello_latenza(ui, t);
            }
        });
        if let Some(stato) = self.egui_stato.as_mut() {
            stato.handle_platform_output(&finestra, uscita.platform_output);
        }
        let ritardo = uscita.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
        self.prossimo_ridisegno = match ritardo {
            Some(d) if d.is_zero() => Some(Instant::now()),
            Some(d) if d < Duration::from_secs(3600) => Some(Instant::now() + d),
            _ => None,
        };

        // La stanza dietro i pannelli; in pausa anche la sfera e il tempo fermi.
        let scena = self.scena(self.ms(tempo::qpc()), matches!(stato_ora, Stato::Pausa));
        if let Some(g) = self.grafica.as_mut() {
            carica_texture(g, &mut uscita.textures_delta);
            let primitive = self.egui_ctx.tessellate(uscita.shapes, uscita.pixels_per_point);
            let schermo = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [g.config.width, g.config.height],
                pixels_per_point: uscita.pixels_per_point,
            };
            if let Some(frame) = g.acquisisci() {
                g.disegna(
                    frame,
                    Some(&scena),
                    Some(StratoEgui { primitive: &primitive, schermo: &schermo, nuove: true }),
                );
                self.frame_disegnati += 1;
                static PRIMO_MENU: std::sync::Once = std::sync::Once::new();
                PRIMO_MENU.call_once(|| sistema::segna_memoria(sistema::PRIMO_MENU));
            }
            libera_texture(g, &mut uscita.textures_delta);
        }
        uscita.textures_delta.clear();
        // Il pannello del giro va ricalcolato: le texture di egui possono essere cambiate.
        self.pannello = None;

        if home.pagina != self.home_pagina_prima {
            // Una pagina nuova si disegna dall'alto e con i suoi dati (lo storico) già pronti.
            self.home_pagina_prima = home.pagina.clone();
            self.ridisegna();
        }
        self.home = home;
        if cfg != self.config {
            // Ogni cambio dalle pagine (scenario scelto, preferiti, impostazioni) si salva.
            self.config = cfg;
            if azione == Azione::Nessuna {
                azione = Azione::Impostazioni;
            } else {
                self.da_salvare = true;
            }
        }
        self.esegui(azione);
        // Si scrive il file solo a mouse rilasciato: trascinare un valore cambia le impostazioni a ogni frame.
        if self.da_salvare && !self.egui_ctx.input(|i| i.pointer.any_down()) {
            self.salva_config();
        }
    }

    pub fn esegui(&mut self, azione: Azione) {
        match azione {
            Azione::Nessuna => {}
            Azione::Impostazioni => {
                self.config = self.config.clone().normalizzata();
                self.applica_config();
                self.da_salvare = true;
                self.testo_pannello_menu = None;
                self.ridisegna();
            }
            Azione::Inizia => {
                // Rigioca dal riepilogo risponde solo dopo l'attesa (il pulsante è spento, qui si ricontrolla).
                if pulsanti_pronti(self.stato, self.entrata, Instant::now()) {
                    self.inizia_giro();
                }
            }
            Azione::Prossimo => {
                if let Some(id) = self.home.prossimo().map(str::to_string) {
                    self.config.scenario = id;
                    self.esegui(Azione::Inizia);
                }
            }
            Azione::Riprendi => self.riprendi(),
            Azione::EsciDalGiro | Azione::TornaAlMenu => self.torna_al_menu(),
            Azione::Statistiche => {
                self.salva_se_serve();
                // Le statistiche aprono sullo scenario del giro appena fatto, o su quello scelto nel menu.
                self.vista.scenario = match self.stato {
                    Stato::Riepilogo(_) => self.scenario().id.clone(),
                    _ => self.config.scenario.clone(),
                };
                self.torna_al_menu();
                // Si riapre sulla scheda di prima, ma non su un giro aperto.
                self.vista.dettaglio = None;
                self.home.pagina = Pagina::Statistiche;
            }
            Azione::ProvaSuono(i) => {
                // Anche a fine trascinamento del volume: il valore nuovo si applica e si salva.
                self.esegui(Azione::Impostazioni);
                if i == u8::MAX {
                    self.suoni.suona(Suono::Colpo);
                } else {
                    self.suoni.suona_timbro(usize::from(i));
                }
            }
            Azione::Aggiorna => {
                self.salva_se_serve();
                self.aggiornamento.scarica_e_sostituisci();
                self.ridisegna();
            }
            Azione::Chiudi => {
                self.salva_se_serve();
                aggiornamento::aspetta_sostituzione();
                std::process::exit(0)
            }
        }
    }

    /// La presentazione in uso è col vsync (Fifo)? La legge dalla swapchain, non dalle impostazioni.
    pub fn vsync(&self) -> bool {
        self.grafica.as_ref().is_some_and(|g| g.presentazione() == wgpu::PresentMode::Fifo)
    }

    pub fn imposta_vsync_e_limite(&mut self, vsync: bool, limite: u32) {
        self.config.vsync = vsync;
        self.config.limite_fps = limite;
        self.applica_config();
    }

    fn deve_disegnare_il_giro(&self) -> bool {
        self.stato == Stato::Giro && self.in_primo_piano && !self.ridotta
    }
}

impl ApplicationHandler for App {
    /// Il thread dell'aggiornamento ha cambiato stato: si ridisegna il menu; a .exe nuovo pronto, si salva, lo si
    /// avvia e si esce.
    fn user_event(&mut self, _el: &ActiveEventLoop, _evento: ()) {
        if matches!(self.aggiornamento.stato(), aggiornamento::Stato::Pronto(_)) && self.stato != Stato::Giro
        {
            self.salva_se_serve();
            if self.aggiornamento.riavvia().is_ok() {
                std::process::exit(0);
            }
        }
        self.ridisegna();
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.finestra.is_some() {
            return;
        }
        let monitor = el.primary_monitor().or_else(|| el.available_monitors().next());
        self.hz_schermo =
            monitor.as_ref().and_then(|m| m.refresh_rate_millihertz()).map_or(0.0, |h| f64::from(h) / 1000.0);
        let schermo_intero = if std::env::args().any(|a| a == "--finestra") {
            None
        } else {
            match (&monitor, self.config.schermo_intero_esclusivo) {
                (Some(m), true) => modo_migliore(m)
                    .map(Fullscreen::Exclusive)
                    .or(Some(Fullscreen::Borderless(Some(m.clone())))),
                (m, _) => Some(Fullscreen::Borderless(m.clone())),
            }
        };
        if let Some(Fullscreen::Exclusive(m)) = &schermo_intero {
            self.hz_schermo = f64::from(m.refresh_rate_millihertz()) / 1000.0;
        }
        // La swapchain DXGI non si crea su una finestra già in modalità esclusiva (DXGI_ERROR_INVALID_CALL):
        // si parte senza bordi a tutto schermo e si passa all'esclusivo subito dopo.
        let esclusivo = match &schermo_intero {
            Some(Fullscreen::Exclusive(_)) => schermo_intero.clone(),
            _ => None,
        };
        let iniziale = match schermo_intero {
            Some(Fullscreen::Exclusive(_)) => Some(Fullscreen::Borderless(monitor.clone())),
            altro => altro,
        };
        let mut attributi = Window::default_attributes().with_title("aimpro").with_fullscreen(iniziale);
        // L'icona messa nell'.exe da build.rs (risorsa 1), per la finestra e per la barra delle applicazioni.
        {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            if let Ok(icona) = winit::window::Icon::from_resource(1, None) {
                attributi = attributi.with_window_icon(Some(icona.clone())).with_taskbar_icon(Some(icona));
            }
        }
        let finestra = match el.create_window(attributi) {
            Ok(f) => Arc::new(f),
            Err(e) => {
                sistema::errore_fatale(&format!("la finestra non si crea: {e}"), self.banco.is_some());
                el.exit();
                return;
            }
        };
        match Grafica::new(finestra.clone(), self.config.vsync) {
            Ok(g) => {
                self.grafica = Some(g);
                self.raccogli_scenari();
                // Mirino, colori e tema vanno alla grafica appena c'è.
                self.applica_config();
            }
            Err(e) => {
                sistema::errore_fatale(&format!("la grafica non parte: {e}"), self.banco.is_some());
                el.exit();
                return;
            }
        }
        let stato = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &finestra,
            Some(finestra.scale_factor() as f32),
            None,
            // egui fa l'atlante dei caratteri largo quanto il lato massimo delle texture: con quello della scheda
            // (16 384 pixel) sono 16 384 x 32 pixel già al primo frame, in RAM e da caricare in scheda video.
            // 2048 bastano per i pochi caratteri del menu.
            self.grafica
                .as_ref()
                .map(|g| (g.device.limits().max_texture_dimension_2d as usize).min(LATO_ATLANTE)),
        );
        self.egui_stato = Some(stato);
        if let Some(g) = self.grafica.as_mut() {
            let d = finestra.inner_size();
            g.ridimensiona(d.width, d.height, finestra.scale_factor() as f32);
        }
        if esclusivo.is_some() {
            finestra.set_fullscreen(esclusivo);
        }
        self.finestra = Some(finestra.clone());
        if let Some(b) = self.banco.as_mut() {
            b.avvia(crate::sistema::hwnd_di(&finestra));
        }
        finestra.request_redraw();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, evento: WindowEvent) {
        let Some(finestra) = self.finestra.clone() else {
            return;
        };
        let nel_giro = self.stato == Stato::Giro;
        // RedrawRequested non è un input: egui-winit risponde "ridisegna" anche a quello, e il menu si
        // richiamerebbe da solo all'infinito (misurato: 900 frame al secondo a menu fermo).
        let input = !nel_giro && !matches!(evento, WindowEvent::RedrawRequested);
        if input && let Some(stato) = self.egui_stato.as_mut() {
            let risposta = stato.on_window_event(&finestra, &evento);
            if risposta.repaint {
                self.ridisegna();
            }
        }
        match evento {
            WindowEvent::CloseRequested => {
                self.salva_se_serve();
                el.exit();
            }
            WindowEvent::Resized(d) => {
                if let Some(g) = self.grafica.as_mut() {
                    g.ridimensiona(d.width, d.height, finestra.scale_factor() as f32);
                }
                self.ridotta = d.width == 0 || d.height == 0;
                if self.ridotta {
                    self.pausa();
                }
                self.pannello = None;
                self.ridisegna();
            }
            WindowEvent::Focused(f) => {
                self.in_primo_piano = f;
                if !f {
                    self.pausa();
                }
            }
            WindowEvent::Occluded(o) => {
                self.ridotta = o;
                if o {
                    self.pausa();
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.physical_key {
                    // Lo spazio salta il conto alla rovescia.
                    PhysicalKey::Code(KeyCode::Space) if self.stato == Stato::Giro => self.salta_conto(),
                    PhysicalKey::Code(KeyCode::Escape) => match self.stato {
                        Stato::Giro => self.pausa(),
                        Stato::Pausa => self.riprendi(),
                        // Esc dal dettaglio di un giro, nella pagina Statistiche, torna all'elenco.
                        Stato::Menu
                            if self.home.pagina == Pagina::Statistiche && self.vista.dettaglio.is_some() =>
                        {
                            self.vista.dettaglio = None;
                            self.ridisegna();
                        }
                        // Esc chiude la finestra delle impostazioni.
                        Stato::Menu if self.home.pagina == Pagina::Impostazioni => {
                            self.home.pagina = Pagina::Home;
                            self.ridisegna();
                        }
                        _ => {}
                    },
                    // R ricomincia lo stesso scenario da capo, dal giro, dalla pausa o dal riepilogo.
                    PhysicalKey::Code(KeyCode::KeyR) => self.ricomincia(),
                    PhysicalKey::Code(KeyCode::F3) => {
                        self.pannello_visibile = !self.pannello_visibile;
                        self.pannello = None;
                        self.ridisegna();
                    }
                    _ => {}
                }
            }
            // Fuori dal giro al massimo 60 frame al secondo, anche quando Windows chiede di ridisegnare da sé
            // (succede a raffica mentre il mouse si muove sopra la finestra): il frame in più si rimanda.
            WindowEvent::RedrawRequested if !nel_giro && !self.ridotta => {
                if self.ultimo_frame_menu.is_some_and(|u| u.elapsed() < self.intervallo_menu()) {
                    self.ridisegna();
                } else {
                    self.frame_menu();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(mut b) = self.banco.take() {
            let continua = b.passo(self);
            self.banco = Some(b);
            if !continua {
                el.exit();
                return;
            }
        }
        if self.deve_disegnare_il_giro() {
            el.set_control_flow(ControlFlow::Poll);
            self.frame_giro();
            return;
        }
        match self.prossimo_ridisegno {
            Some(t) if !self.ridotta => {
                let dovuto = self.ultimo_frame_menu.map_or(t, |u| t.max(u + self.intervallo_menu()));
                if dovuto <= Instant::now() {
                    self.prossimo_ridisegno = None;
                    if let Some(f) = &self.finestra {
                        f.request_redraw();
                    }
                    el.set_control_flow(ControlFlow::Wait);
                } else {
                    el.set_control_flow(ControlFlow::WaitUntil(dovuto));
                }
            }
            _ => el.set_control_flow(if self.banco.is_some() {
                ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50))
            } else {
                ControlFlow::Wait
            }),
        }
    }
}

/// Lo storico e la sintesi di ogni giro per le statistiche, in una lettura sola della cartella.
fn carica_storico() -> (Storico, Statistiche) {
    let mut sintesi = Vec::new();
    let s = Storico::carica_con(storico::cartella_predefinita(), |g, p| {
        sintesi.push(Sintesi::da_giro(g, Some(p)));
    });
    (s, Statistiche::da_sintesi(sintesi))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn riprendi_e_rigioca_aspettano_400_ms_il_menu_no() {
        let e = Instant::now();
        let ms = |n| e + Duration::from_millis(n);
        let riepilogo = Stato::Riepilogo(Riepilogo {
            colpi: 0,
            errori: 0,
            precisione: None,
            tempo_medio_ms: None,
            tracking: None,
            punti: None,
        });
        for stato in [Stato::Pausa, riepilogo] {
            assert!(!pulsanti_pronti(stato, Some(e), e), "{stato:?}");
            assert!(!pulsanti_pronti(stato, Some(e), ms(399)), "{stato:?}");
            assert!(pulsanti_pronti(stato, Some(e), ms(400)), "{stato:?}");
        }
        // Dalla home Gioca parte subito, anche con l'istante rimasto dal riepilogo.
        assert!(pulsanti_pronti(Stato::Menu, Some(e), e));
    }
}

/// Gli fps del giro come si leggono: i frame contati su un quarto di secondo, così il numero resta leggibile.
#[derive(Default)]
struct ContaFps {
    da: i64,
    ultimo: i64,
    frame: u32,
    mostrati: u32,
}

impl ContaFps {
    fn frame(&mut self, adesso: i64) {
        // Si contano gli intervalli fra un frame e l'altro: il frame che apre la finestra non conta. Dopo una
        // pausa o fra un giro e l'altro (un buco di più di un quarto di secondo) si riparte da capo, tenendo il
        // numero di prima.
        let ultimo = std::mem::replace(&mut self.ultimo, adesso);
        if self.da == 0 || adesso < self.da || tempo::ms(adesso - ultimo) > 250.0 {
            self.da = adesso;
            self.frame = 0;
            return;
        }
        self.frame += 1;
        let passati = tempo::ms(adesso - self.da);
        if passati >= 250.0 {
            self.mostrati = (f64::from(self.frame) * 1000.0 / passati).round() as u32;
            self.da = adesso;
            self.frame = 0;
        }
    }
}

#[cfg(test)]
mod test_fps {
    use super::*;

    #[test]
    fn gli_fps_si_contano_su_un_quarto_di_secondo() {
        let mut f = ContaFps::default();
        let passo = tempo::tick(1000.0 / 240.0);
        let mut t = 1_000_000;
        for _ in 0..70 {
            f.frame(t);
            t += passo;
        }
        assert!((239..=241).contains(&f.mostrati), "{}", f.mostrati);
        // Dopo una pausa di un secondo il numero resta quello di prima e si rimisura da capo.
        t += tempo::tick(1000.0);
        f.frame(t);
        assert!((239..=241).contains(&f.mostrati), "{}", f.mostrati);
    }
}
