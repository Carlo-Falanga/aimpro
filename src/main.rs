//! aimpro: aim trainer nativo per Windows, a bassa latenza.
//!
//! `aimpro`            il gioco
//! `aimpro --bench`    il banco di prova: misura da solo ed esce (`--secondi N` per fase di giro, `--uscita file`)
//! `--finestra`        in una finestra normale invece che a schermo intero (per le prove)
//! `--avvio file`      esce appena presentato il primo frame del menu e aggiunge al file i tempi dell'avvio
//! `aimpro --converti <cartella dei .sce> <cartella di uscita>`  converte gli scenari di KovaaK's ed esce

// In release niente finestra della console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aggiornamento;
mod allocazioni;
mod app;
mod aspetto;
mod banco;
mod bersagli;
mod camera;
mod cifre;
mod config;
mod convertitore;
mod giro;
mod giro_kovaaks;
mod grafica;
mod home;
mod impostazioni;
mod ingresso;
mod interfaccia;
mod kovaaks;
mod latenza;
mod mirino;
mod misure;
mod playlist;
mod registro;
mod rete;
mod scenari;
mod schermata_statistiche;
mod sensibilita;
mod sistema;
mod statistiche;
mod storico;
mod suoni;
mod tempo;

use std::path::PathBuf;

use winit::event_loop::{DeviceEvents, EventLoop};

#[global_allocator]
static ALLOCATORE: allocazioni::Contatore = allocazioni::Contatore;

/// Avvisi ed errori di wgpu e winit sulla console (in debug). Gli errori che impediscono di partire vanno anche
/// in `errore.txt` e in una finestra di messaggio (`sistema::errore_fatale`).
struct Registro;

impl log::Log for Registro {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("[{}] {}: {}", r.level(), r.target(), r.args());
        }
    }

    fn flush(&self) {}
}

static REGISTRO: Registro = Registro;

fn argomento(nome: &str) -> Option<String> {
    let mut a = std::env::args().skip_while(|x| x != nome);
    a.next()?;
    a.next()
}

fn main() {
    sistema::segna_avvio();
    if let Some(file) = argomento("--avvio") {
        let _ = sistema::SOLO_AVVIO.set(PathBuf::from(file));
    }
    let _ = log::set_logger(&REGISTRO).map(|()| log::set_max_level(log::LevelFilter::Warn));
    if let Some(da) = argomento("--converti") {
        // La release non ha una console sua: l'esito va in quella da cui è lanciato, se c'è.
        #[cfg(not(debug_assertions))]
        // SAFETY: nessun puntatore; se il padre non ha una console la chiamata fallisce e non succede niente.
        let _ = unsafe {
            windows::Win32::System::Console::AttachConsole(
                windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
            )
        };
        let a =
            std::env::args().skip_while(|x| x != "--converti").nth(2).unwrap_or_else(|| "convertiti".into());
        match convertitore::converti_cartella(std::path::Path::new(&da), std::path::Path::new(&a)) {
            Ok((fatti, saltati)) => println!("convertiti {fatti}, saltati {saltati}: {a}/rapporto.md"),
            Err(e) => {
                eprintln!("conversione non riuscita: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let col_banco = std::env::args().any(|a| a == "--bench");
    // Un panic finisce in errore.txt e in una finestra di messaggio: senza console non lo vedrebbe nessuno.
    std::panic::set_hook(Box::new(move |info| {
        let testo = format!("{info}\n\n{}", std::backtrace::Backtrace::force_capture());
        sistema::errore_fatale(&testo, col_banco);
    }));

    let banco = col_banco.then(|| {
        // Al più 25 s per fase: il giro dura 30 s e finirebbe dentro la fase.
        let secondi = argomento("--secondi")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|s| s.is_finite())
            .unwrap_or(15.0)
            .clamp(1.0, 25.0);
        let uscita = argomento("--uscita").map(PathBuf::from).unwrap_or_else(|| {
            let istante =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            PathBuf::from("misure").join(format!("bench-{istante}.md"))
        });
        banco::Banco::new(uscita, secondi)
    });

    // Il .vecchio lasciato da un aggiornamento: il processo di prima può essere ancora in chiusura, quindi in un
    // thread che riprova per qualche secondo, fuori dall'avvio.
    if let Ok(exe) = std::env::current_exe()
        && aggiornamento::percorso_vecchio(&exe).exists()
    {
        std::thread::spawn(move || aggiornamento::pulisci_vecchio(&exe, 40));
    }

    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            sistema::errore_fatale(&format!("il ciclo degli eventi non parte: {e}"), col_banco);
            std::process::exit(1);
        }
    };
    // Il mouse lo legge il thread del Raw Input: winit non deve registrarsi per gli stessi eventi (la
    // registrazione è una sola per processo).
    event_loop.listen_device_events(DeviceEvents::Never);
    sistema::segna_memoria("ciclo degli eventi creato");
    let mut app = app::App::new(banco, event_loop.create_proxy());
    sistema::segna_memoria("programma pronto (impostazioni, misure, thread del mouse)");
    if let Err(e) = event_loop.run_app(&mut app) {
        sistema::errore_fatale(&format!("il ciclo degli eventi si è fermato: {e}"), col_banco);
    }
    aggiornamento::aspetta_sostituzione();
    if sistema::ERRORE_FATALE.load(std::sync::atomic::Ordering::SeqCst) {
        std::process::exit(1);
    }
}
