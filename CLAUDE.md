# aimpro

Aim trainer nativo per Windows, a bassa latenza, di Carlo. Il contesto del progetto sta in
`D:\dev\contesti\aimpro\CONTESTO.md` (chiave `aimpro` in `~/.claude/carlo/progetti.json`).

## Stack

| Pezzo | Versione | Perché |
|---|---|---|
| Rust | 1.100.0, edition 2024, fissato in `rust-toolchain.toml` (target `x86_64-pc-windows-msvc`) | niente garbage collector né runtime: nessuna pausa imprevista nel frame; controllo su allocazioni e thread |
| winit | 0.30.13, senza X11 e Wayland | finestra, tastiera, schermo intero esclusivo alla frequenza più alta del monitor |
| wgpu | 30.0.2, solo backend DX12 e WGSL | DX12 è l'API nativa di Windows: swapchain flip, `Immediate` con vsync spento, frame latency 1 |
| Raw Input di Windows | crate `windows` 0.62.2 | count grezzi del mouse, senza accelerazione né cursore, con l'istante QPC di ogni evento |
| ab_glyph | 0.2.32 | disegna 0-9, % e le lettere di FPS di Roboto Bold una volta all'avvio, per l'atlante delle cifre del giro |
| egui, egui-wgpu, egui-winit | 0.37.0 | solo menu, pausa, riepilogo, statistiche e pannello F3: nel frame del giro egui non gira (col pannello aperto, 4 volte al secondo) |
| glam, bytemuck | 0.34.3, 1.25.2 | vettori e buffer per la GPU |
| embed-resource | 3.0.12, solo alla compilazione (`build.rs`) | mette `icona/aimpro.ico` dentro l'.exe come risorsa: icona in Esplora risorse, nella barra delle applicazioni e sulla finestra |
| serde, toml | 1.0.229, 1.2.2 | le impostazioni in `%APPDATA%\aimpro\config.toml` e lo storico dei giri |
| serde_json | 1.0.154 | solo per leggere la risposta delle API di GitHub nel controllo degli aggiornamenti |
| WASAPI di Windows | crate `windows` 0.62.2 (`Win32_Media_Audio`) | i suoni, da un thread a parte: nessuna libreria audio in più |
| WinHTTP e CNG di Windows | crate `windows` 0.62.2 | la rete (una GET, nel thread dell'aggiornamento) e lo SHA-256 (`BCryptHash`): niente librerie di rete né di crittografia in più |

Release compilata con `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`.

### Alternative scartate (21/11/2026)
- **Webapp con WebGL2 o WebGPU** (il primo piano): il browser aggiunge il suo compositore, il ciclo di
  `requestAnimationFrame` legato al vsync e la sua gestione del mouse; il ritardo non si controlla e non si misura
  con PresentMon. Carlo ha scelto il programma nativo dal menu.
- **Three.js**: stessa strada del browser, con in più una libreria pesante per una scena di una sfera.
- **Rust compilato in WASM**: il codice sarebbe Rust ma il percorso input→schermo resterebbe quello del browser.
- **Bevy**: motore completo con ECS, scheduler multi-thread e pipeline di rendering sue; per una stanza e una sfera
  è un ciclo dei frame che non controlliamo noi, più dipendenze e più lavoro per frame. Con winit + wgpu il frame è
  scritto a mano e ogni passo si misura.

## Come è fatto

- `ingresso.rs`: un thread con una finestra solo messaggi, registrata per il Raw Input del mouse (RIDEV_INPUTSINK)
  solo durante il giro. Somma i count in atomici con l'istante QPC; i clic vanno in una coda fissa con i totali del
  loro istante. winit non si registra per gli stessi eventi (`listen_device_events(Never)`).
- `app.rs`, il frame del giro: limite di fps (se c'è) → `get_current_texture` (l'attesa della swapchain) → i clic,
  ognuno valutato con la visuale del suo istante → il movimento letto all'ultimo momento → matrici → disegno →
  `present`. Nel menu, in pausa e nel riepilogo non c'è ciclo: si ridisegna solo su evento, al massimo 60 volte al
  secondo (scelta di Carlo, 22/11; col menu non in primo piano solo se ci passa sopra il mouse). Finestra non in primo piano o ridotta: il
  giro va in pausa e non si disegna. Il pannello F3 si ricalcola dopo `present`, sugli ultimi 4096 campioni.
- `grafica.rs` e `scena.wgsl`: stanza a griglia, sfere disegnate per pixel (raggio contro sfera, fino a 8 istanze in
  una draw), mirino, tempo, conto alla rovescia e punteggio dal vivo come rettangoli istanziati, riscritti solo
  quando cambiano. Le cifre sono in Roboto Bold (Carlo, 06/12/2026: niente sette segmenti): `cifre.rs` disegna
  0-9, % e F P S (per gli fps in alto a destra, se accesi) una volta all'avvio (ab_glyph) in un atlante R8 con i mipmap, e ogni cifra è un rettangolo che lo legge. I dati del frame (visuale, tempo di gioco, sfera guardata, raffica in corso, schermo: 128 byte)
  vanno nella lista dei comandi come costanti immediate (root constants di DX12), senza `write_buffer`. Il moto
  delle sfere lo calcola anche lo shader: ogni sfera ha un tratto (angoli e velocità di partenza, istante) e un
  istante di comparsa; il buffer delle sfere si riscrive solo quando un tratto cambia (un colpo, un cambio di
  direzione), non a ogni frame. Il colore di una sfera viene dal suo stato (normale, guardata, colpita) con
  `colore_bersaglio` nello shader; i colori e il tema della stanza stanno nello stesso buffer. Una sfera abbattuta
  sparisce subito, senza dissolvenza (Carlo, 06/12/2026).
- `mirino.rs`: il mirino a parametri (croce, punto, cerchio; lunghezza, spessore, spazio, bordo, colore). `pezzi` dà
  la geometria in pixel una volta sola e la usano sia il giro (rettangoli e anelli istanziati) sia l'anteprima delle
  impostazioni: l'anteprima è uguale al giro pixel per pixel.
- `aspetto.rs`: i colori dei bersagli, i tre temi della stanza (Grafite, quella di prima; Notte; Sabbia) come punti di
  partenza, i colori della stanza scelti a mano (pareti, pavimento, soffitto, righe; testo del giro chiaro o scuro
  secondo il contrasto) e la griglia (nessuna, larga ogni 4 m, fitta anche al metro). Antialiasing dei bersagli: 1,
  2, 4 o 8 raggi per pixel sui corpi (`fs_corpo`), bordo analitico di un pixel sulle sfere (netto se spento).
- `suoni.rs`: i suoni del giro (sparo, raffica, colpo a segno, errore, comparsa). Ognuno suona un timbro scelto in
  Impostazioni da un catalogo di 36 timbri morbidi (blip, pop, legni, campanelle, gocce, tonfi; nessuno da arma,
  Carlo 06/12/2026), sintetizzati all'avvio (nessun file, nessun suono di altri) alla stessa intensità e col picco a
  0,6. Predefiniti: Blip per lo sparo, Tap per la raffica, Pop per il colpo, Thump per l'errore, niente per la
  comparsa. Li suona un
  thread con WASAPI in modalità condivisa (48 kHz stereo float, convertito da Windows). Il frame incrementa un
  contatore atomico e, solo se il thread dorme, lo sveglia con `SetEvent`: niente attese né allocazioni. WASAPI si
  apre alla richiesta sull'uscita predefinita del momento, tiene in coda un periodo del motore audio (di solito
  10 ms) e dopo 3 secondi di silenzio chiude il flusso, così un'uscita cambiata si prende al suono dopo; se
  l'uscita si stacca mentre suona, si riapre subito senza perdere i suoni in attesa. Il thread ha priorità alta.
- `impostazioni.rs`: le parti Mirino, Bersagli e stanza, Suoni della pagina Impostazioni (la parte Sensibilità sta in
  `interfaccia.rs`).
- `scenari.rs` e `scenari/*.toml`: gli scenari (formato qui sotto). Quelli di aimpro sono dentro l'.exe
  (`include_str!`), quelli di chi gioca in `%APPDATA%\aimpro\scenari\`.
- `giro.rs`, `camera.rs`, `sensibilita.rs`, `config.rs`: il giro (sfere, moto, colpi, tracking, conto alla
  rovescia), la visuale, la conversione delle sensibilità e le impostazioni (con i preferiti e il primo avvio).
  Gradi per count a sensibilità 1: CS2 e Apex Legends 0,022, Valorant 0,07, Overwatch 2 e Destiny 2 0,0066,
  Marathon 0,0033; oppure i cm/360 scritti direttamente. FOV: CS2 e Apex (dal valore del menu con `cl_fovScale`) su
  4:3, Marathon col suo moltiplicatore (valore × 0,96 = gradi orizzontali su 16:9), gli altri orizzontali su 16:9.
  Fonti e date nel commento in cima a
  `sensibilita.rs`. Sensibilità verticale con un moltiplicatore (`camera::ruota`); sensibilità a caso entro ±N%, a
  ogni giro o ogni N secondi di gioco, col valore usato nel riepilogo (il banco non la usa).
  La durata di ogni giro è nelle impostazioni, 60 secondi di base, per tutti gli scenari (Carlo, 06/12/2026: "di
  base lo portiamo a 60, poi se uno vuole dalle impostazioni se lo mette come vuole"; prima lo standard era 30 s).
  Record e statistiche sono per id di scenario; il record, la colonna Best e la classifica coi soli giri standard
  confrontano solo giri della stessa durata (la pagina Statistiche mostra tutte le durate). Ogni clic si valuta con la visuale e con le posizioni
  delle sfere del suo istante; il tracking somma il tempo con il mirino su una sfera e il tasto sinistro giù, fra un
  evento del tasto e l'altro e a ogni frame (negli scenari di KovaaK's con l'arma semiautomatica anche senza
  premere, come il punteggio a tempo di KovaaK's). Nel tracking e negli scenari coi bersagli con vita il tasto tenuto
  giù spara a raffica, 15 colpi al secondo (`RAFFICA_MS`), anche cliccando: un bersaglio con vita N cade al colpo
  N, e un colpo fuori è un errore (non nel tracking, dove i colpi servono solo al suono).
- `home.rs`: la home copiata da quella di KovaaK's (sezione "La home" qui sotto), con Statistiche e Impostazioni
  come pagine sotto la stessa barra, e la pagina del primo avvio. Tutto disegnato a mano su una tela di 1920x1080
  punti scalata sullo schermo. `playlist.rs`: le playlist e quella in corso.
- `registro.rs`: per ogni bersaglio colpito il tempo dal colpo prima (con una sfera sola, o con l'attesa di
  comparsa, dalla comparsa; pause tolte), la distanza angolare dal
  precedente (per il primo, dalla visuale di partenza) e gli overshoot (il mirino entra nella sfera e ne esce senza
  colpirla, controllato a ogni clic con la visuale del suo istante e a ogni frame dopo il movimento: un passaggio
  che entra ed esce dentro lo stesso frame non si vede, e col limite a 240 fps un frame dura 4,17 ms). Legge il giro
  solo dalla sua parte pubblica; la memoria (1024 bersagli) si prepara all'avvio, nel frame non alloca.
- `storico.rs`: lo storico dei giri (formato qui sotto), il record per scenario (solo i giri coi parametri
  standard) e l'ultimo giro giocato.
- `statistiche.rs`, `schermata_statistiche.rs`: i conti delle statistiche (andamento con media mobile, giorni,
  settimana contro settimana, punti deboli per direzione e distanza, giri migliori, dettaglio di un giro) e la
  pagina Statistiche della home, con i grafici disegnati dal painter di egui. Si calcolano solo in quella pagina,
  fuori dal giro, da una sintesi per giro preparata quando lo storico si legge (`Storico::carica_con`, una lettura
  sola) o quando un giro finisce: in memoria restano pochi numeri per giro, e il dettaglio rilegge il file del
  giro quando lo si apre. Il punteggio è `GiroSalvato::punteggio` (colpi, o percentuale del tracking al decimo);
  record, grafici e confronti contano solo i giri coi parametri standard e la sensibilità fissa, gli altri restano nell'elenco.
- `latenza.rs`, `misure.rs`, `banco.rs`, `allocazioni.rs`: le misure, il pannello F3 e il banco `--bench`.
- `aggiornamento.rs`, `rete.rs`: l'aggiornamento dall'app (qui sotto).

## L'aggiornamento dall'app

- **Il numero di build** lo scrive la CI dentro l'.exe: `AIMPRO_BUILD` = `github.run_number`, letto con
  `option_env!`, lo stesso numero del tag `v<versione>-build.<numero>` della release. Il menu lo mostra in fondo
  ("build 13"); una build locale non ha numero ("build locale") e non controlla niente.
- **Il controllo**: all'avvio, se "Aggiornamenti: controlla all'avvio" è acceso (lo è di base; un `config.toml`
  di prima senza il campo `controlla_aggiornamenti` lo prende acceso) e non è il banco, un thread fa una GET con
  WinHTTP a `https://api.github.com/repos/Carlo-Falanga/aimpro/releases/latest`, senza token e con il solo
  `User-Agent: aimpro/<versione>` (proxy di sistema, timeout 10 s, letture 30 s). Se la build del tag è più nuova e
  la release ha `aimpro.exe` e `aimpro.exe.sha256`, il menu mostra "Aggiornamento disponibile" con le due build e
  "Aggiorna e riavvia". Senza rete, con un errore delle API o all'ultima versione non compare niente. L'avvio non
  aspetta il thread: lo sveglia un evento del ciclo (`EventLoopProxy`) quando ha qualcosa da mostrare.
- **"Aggiorna e riavvia"**: un thread scarica `aimpro.exe.sha256` e `aimpro.exe` (al più 64 MB; il menu mostra i MB
  e la percentuale), controlla lo SHA-256 e l'intestazione `MZ`, scrive `<exe>.nuovo` accanto all'.exe in uso,
  rinomina l'.exe in uso in `<exe>.vecchio` (un .exe in uso si può rinominare, non cancellare) e mette il nuovo al
  suo posto; poi il thread principale salva le impostazioni, avvia il nuovo con gli stessi argomenti ed esce. Vale
  per qualunque nome abbia l'.exe (anche `aimpro (1).exe`). All'avvio dopo, un thread cancella `<exe>.vecchio`
  (riprova per 10 s: il processo di prima può essere ancora in chiusura). Ogni errore (rete, download interrotto,
  SHA diverso, cartella non scrivibile) lascia l'.exe di prima e nel menu "Aggiornamento non riuscito", il motivo
  e "Riprova". Durante il download "Inizia" è spento. Il nuovo .exe si scrive con `sync_all` prima delle rinomine, e
  chi chiude aimpro mentre le rinomine sono a metà aspetta che finiscano (dopo, non ne partono altre). Se il nuovo non riparte da solo, il menu
  dice "Build N installata" e di riaprire aimpro, senza "Riprova".
- **Mai durante il giro**: entrando nel giro (`cursore_di_gioco`, anche alla ripresa dalla pausa) la richiesta in
  corso si chiude subito con `WinHttpCloseHandle` (anche a metà di nome, connessione, TLS o attesa della risposta) e
  nessuna ne parte finché si gioca; il controllo la rifà quando si esce dal giro (al più 5 volte). Nel frame non c'è
  niente dell'aggiornamento. Il banco non va in rete. Provato col finto GitHub in modo `lento`: le richieste
  iniziate prima di un giro si chiudono quando il giro parte, e la successiva riesce a giro finito.
- **La prima volta**: le release pubblicate prima di questa funzione non hanno il numero dentro e non si
  aggiornano da sole: la prima release con questa funzione va scaricata a mano una volta.

Come si prova senza toccare le release vere: si compila con una build finta e con le API puntate al finto GitHub
locale, e si avvia in una cartella di prova con `APPDATA` di prova:

```
AIMPRO_BUILD=5 AIMPRO_API_PROVA=http://127.0.0.1:8765/latest.json cargo build --release
python strumenti/finto_github.py <un aimpro.exe da servire> sha-sbagliato   # o giusto, exe-404, interrotto
```

`AIMPRO_API_PROVA` esiste solo nelle build che lo ricevono al momento della compilazione: le release non ce l'hanno
e accettano solo indirizzi `https`. Con il solo `AIMPRO_BUILD=5` la prova va contro le release vere (scarica
l'ultima).

## Gli scenari

La libreria di aimpro ha 25 scenari (scritti da 30 secondi; si giocano con la durata delle impostazioni), coi nomi e le categorie di KovaaK's (scelta di Carlo,
06/12/2026; le meccaniche sono di aimpro), scelti ben diversi fra loro: Static Clicking (1wall6targets TE,
1wall 6targets small, Tile Frenzy, Wide Wall 3 Targets, 1wall2targets_smallflicks 60s, Reflex Flick - Easy),
Target Switching coi bersagli con vita (voxTargetSwitch, patTargetSwitch, domiSwitch, tamTargetSwitch Smooth Easy,
Switching Spheres), Dynamic Clicking (1wall5targets_pasu, Bounce 180, Floating Heads Timing 400%, Tamspeed 2bpes,
Clicking Dodgy), Smooth Tracking (SmoothBot, Thin Gauntlet, Smoothsphere, Close Long Strafes) e Reactive Tracking
(Close Fast Strafes Invincible, Midrange Long Strafes, Whisphere, Air, Ground Plaza). Gli scenari a parete come
1wall6targets sono più alti che larghi, come su KovaaK's. Gli scenari di prima stanno in `scenari/prove/` e li
usano solo i test.

Uno scenario è un file TOML. Per aggiungerne uno basta metterlo in `%APPDATA%\aimpro\scenari\` o nella sua
sottocartella `kovaaks\` (al più 3000 file `.toml`, letti in ordine di nome in un thread mentre parte la grafica:
misurati 246 file in 22 ms): compare in MY SCENARIOS, o in AIMPRO SCENARIOS insieme a quelli di serie se sta in
`kovaaks\`, nella sua categoria. Un file rovinato o con un
id già usato si salta, e la home lo dice in una riga con il nome del file e il motivo (al più 3 righe e il numero
degli altri); non blocca niente.

```toml
formato = 1                       # versione del formato; un numero più alto si salta
id = "mio"                        # lettere, cifre, - e _ (al più 40): record e statistiche sono per id
nome = "Il mio scenario"          # al più 40 caratteri
categoria = "target-switching"    # static-clicking, target-switching, dynamic-clicking, smooth-tracking,
                                  # reactive-tracking (valgono anche fermi, movimento, tracking, cambio,
                                  # precisione); se manca, dalle regole
difficolta = "media"              # facile, media (se manca), difficile, estrema
descrizione = "Due sfere ferme."  # al più 200 caratteri
durata_s = 30.0                   # 5-300, 30 se manca; nel giro vale la durata delle impostazioni
punteggio = "colpi"               # "colpi" o "tracking"

[bersagli]
numero = 2                        # 1-8 sfere in campo insieme
raggio = 0.4                      # metri, 0,05-2
distanza = 12.0                   # metri dall'occhio, 3-16 (12 se manca)
distanza_minima_gradi = 10.0      # fra le sfere e dalla sfera di prima, 0-40
ritardo_min_ms = 0                # attesa a caso prima che una sfera nuova compaia (reazione), 0-10000
ritardo_max_ms = 0
vita = 1                          # colpi della raffica per abbattere una sfera, 1-60 (solo negli scenari a colpi)
sulla_parete = false              # le sfere nascono appoggiate alla parete di fronte (ognuna alla sua distanza)

[zona]                            # dove nascono le sfere, in gradi dal centro
imbardata_gradi = 40.0            # 0-80, a destra e a sinistra
beccheggio_min_gradi = -10.0      # -45-45
beccheggio_max_gradi = 20.0

[movimento]                       # se manca, le sfere stanno ferme
tipo = "lineare"                  # "fermo", "lineare" (rimbalza ai bordi della zona) o "casuale"
velocita_gradi_s = 12.0           # 0-180
cambio_min_ms = 400               # solo per "casuale": ogni quanto cambia direzione, 50-10000
cambio_max_ms = 900

[stanza]                          # se manca, la stanza di sempre: 36 x 10 m, parete a 18 m, occhio a 1,7 m
larghezza = 12.3                  # metri, 4-60; l'occhio sta nel mezzo
altezza = 12.3                    # 3-40
profondita = 11.9                 # dall'occhio alla parete di fronte, 3-40
dietro = 0.4                      # dall'occhio alla parete dietro, 0,3-40 (1 se manca)
occhio = 6.1                      # altezza dell'occhio dal pavimento
```

Gli scenari "1wall" (1wall6targets TE e small, Tile Frenzy, 1wall5targets_pasu, e la stanza di
1wall2targets_smallflicks) hanno la stanza della loro mappa di KovaaK's, letta dai file `.sce` originali e portata in
metri in proporzione: una scatola quasi cubica con l'occhio a metà altezza e la parete di fronte, dove nascono le
sfere (Carlo, 06/12/2026: su KovaaK's cambia la stanza, non solo dove stanno i pallini). Sulla parete il punto si
sceglie uniforme sul rettangolo della zona portato sulla parete, e la zona (con le sfere al 200%) deve stare dentro
la parete. Una sfera che si muove resta appoggiata alla parete (la distanza si ricalcola con l'angolo, nel giro e
nello shader).

Campi sconosciuti o valori fuori dai limiti rendono il file rovinato (l'avviso dice la riga o il campo); anche una
sfera troppo grande per la sua distanza (il raggio, al 200%, non può superare un quarto della distanza). Se la zona
non ha altezza (o larghezza) tutta la velocità va sull'altro asse. Nei giri
"colpi" ogni clic sulla sfera guardata è un colpo e ogni clic a vuoto un errore; con più sfere conta quella col
centro più vicino al mirino. Nei giri "tracking" il punteggio è la percentuale del giro con il mirino su una sfera e
il tasto sinistro premuto (scelta di Carlo, 25/11/2026). Con un'attesa di comparsa il tempo medio del riepilogo è
quello dalla comparsa al colpo.

In fondo allo Sandbox Browser si cambiano dimensione e velocità dei bersagli prima di giocare (50-200%, uguali per
tutti gli scenari di aimpro; gli scenari di KovaaK's si giocano come sono e restano standard): con parametri diversi dal 100% il giro si salva ma non fa record, e riepilogo e home lo
dicono (scelta di Carlo, 25/11/2026). Negli scenari con le sfere ferme la velocità non conta: il giro resta standard.

Il giro parte con un conto alla rovescia di 3 secondi (le sfere non ci sono ancora), che si salta con un clic o con
lo spazio; nel conto non si contano overshoot. R ricomincia subito lo stesso scenario dal giro, dalla pausa o dal
riepilogo (il giro interrotto non si salva). Riprendi e Rigioca rispondono solo dopo 400 ms (scelta di Carlo,
25/11/2026): un clic di troppo dal giro non li preme. Nel tracking, dopo R o alla ripresa dalla pausa, il tasto
sinistro tenuto giù conta solo dopo averlo rilasciato e ripremuto: il Raw Input dice quando si preme, non se è
già giù. Punteggio e precisione dal vivo stanno in alto a sinistra (nel tracking la percentuale del tempo giocato
finora); si spengono in Impostazioni.

### Gli scenari di KovaaK's (`motore = "kovaaks"`, dal 06/12/2026)

Carlo, 06/12/2026: gli scenari della classifica di Voltaic e i più giocati di KovaaK's, "senza appesantire il
gioco". Un secondo motore gioca i bersagli come li descrive KovaaK's, in metri (1 unità = 0,005 m):

- `bersagli.rs`: il moto di un corpo è a tratti analitici (velocità che va verso quella voluta con accelerazione
  costante, parabola in verticale), con gli eventi di KovaaK's: cambio di strafe a tempi casuali, avanti e indietro
  nella fascia di distanza, pause, salti, atterraggi, pareti. Fra un evento e l'altro la posizione è una formula
  del tempo, uguale sulla CPU e nello shader (`piedi` in `scena.wgsl`): nel frame del giro non si alloca niente.
  Forme: ellissoide (sfera), cilindro, scatola, capsula (il "Cylindrical" di KovaaK's: cilindro con le estremità tonde), con la testa (una sfera) se c'è.
- `kovaaks.rs` e `giro_kovaaks.rs`: fino a 8 profili e 16 corpi, rotazioni, vite, rigenerazione, ricomparsa, arma
  con danno, cadenza, raffica, colpi per clic, caricatore e ricarica; punti per uccisione, per danno e per secondo,
  per la precisione se lo scenario lo chiede. Il punteggio si mostra in punti al decimo.
- `convertitore.rs`: `aimpro --converti <cartella dei .sce> <cartella di uscita>` scrive uno scenario per ogni
  `.sce` che si può giocare e `rapporto.md` coi saltati e le approssimazioni. Legge la mappa a brush e quella JSON
  dell'editor nuovo; la stanza è il guscio della mappa visto dall'occhio e contiene sempre i punti dei bersagli.
  Si saltano armi a proiettili o a carica, punti per distanza, punti persi quando si è colpiti, più di 16 bersagli
  insieme. Sui 262 `.sce` di prova del 06/12/2026: 220 convertiti, 42 saltati. Una .rot ripetuta in `AddedBots` dà
  tanti bersagli in campo quante sono le ripetizioni; i moltiplicatori di efficienza del punteggio non ci sono
  (il rapporto lo dice).
- Dedotto, non misurato: la velocità di un bersaglio è il minimo fra MaxSpeed e Acceleration/Friction (il movimento
  di KovaaK's è in stile Quake, l'attrito a terra frena in proporzione); lo "Spheroid" è una sfera di raggio
  MainBBRadius; un bersaglio col jetpack vola a quota fissa.
- I file di KovaaK's non vanno nel repo (sono di altri autori): li scarica e li converte chi gioca, nella sua
  `%APPDATA%\aimpro\scenari\kovaaks\`. Nel repo c'è solo `scenari/prove/kovaaks-smoothbot.toml`, scritto a mano,
  che usano i test e il banco.

```toml
formato = 2
motore = "kovaaks"
id = "k-smoothbot"                # al più 100 caratteri; nome e descrizione al più 100 e 400
nome = "SmoothBot"
categoria = "smooth-tracking"
durata_s = 60.0

[stanza]                          # 4-200 m di lato, 3-100 di altezza; lato = centro della stanza a destra
larghezza = 51.2                  # dell'occhio (0 se manca)
altezza = 35.2
profondita = 25.6
dietro = 25.6
occhio = 1.1

[arma]
danno = 6.0
intervallo_s = 0.046
automatica = true                 # col tasto tenuto giù
caricatore = 0                    # 0 = infinito; ricarica_s, colpi_per_clic, margine (metri attorno al raggio)

[punti]
per_danno = 1.0                   # per_uccisione, per_secondo, per_colpo, per_errore (tolti per colpo a vuoto)
per_precisione = true

[giro]
invincibili = false               # rotazione (con in_campo bersagli insieme e a_caso), vite (0 = infinite),
                                  # tempo (la scala del tempo dei bersagli)

[comparsa]
punti = [[0.0, 0.0, -24.0]]       # fino a 16 punti, oppure min = [...] e max = [...] (un parallelepipedo)

[[profilo]]                       # fino a 8; numero = quanti corpi in campo
forma = "capsula"                 # ellissoide, cilindro, scatola, capsula; testa, testa_su per la testa
altezza = 2.0
raggio = 0.36
vita = 300.0
velocita = 7.5                    # m/s; accelerazione, controllo_in_aria, gravita, salto, rimbalzo, mult_lato
lato = true                       # strafe; avanti, lato_min_s/max_s, mult_sinistra/destra, avanti_min_s/max_s,
distanza_min = 4.0                # pausa_min_s/max_s, salto_prob, salto_min_s/max_s
distanza_max = 17.5
```

## La home

All'avvio la home, copiata da quella di KovaaK's alle stesse misure (Carlo, 06/12/2026: "un 1 a 1", adattata ad
aimpro), con le scritte in inglese e i colori in bianco e nero su grigi neutri più il lime (#C8F031) solo per ciò
che deve spiccare: PLAY, la scheda aperta, lo scenario scelto, il proprio giro in classifica, la voce di turno, i
preferiti. Il font è Roboto (Apache 2.0, in `font/`).

- La barra in alto: logo (torna alla home), il gioco della sensibilità, STOP PLAYLIST, l'ultimo scenario giocato,
  PLAY (lo scenario scelto o quello di turno della playlist), impostazioni, STATS, la sensibilità in uso, esci.
  Le impostazioni si aprono in una finestra al centro sopra la home scurita (Carlo, 06/12/2026), larga 760 punti
  della tela; si chiudono con la X, con Esc o cliccando fuori.
- Lo Sandbox Browser a sinistra: le schede AIMPRO SCENARIOS, MY SCENARIOS (quelli di `%APPDATA%\aimpro\scenari\`;
  quelli di `kovaaks\` stanno in AIMPRO SCENARIOS; le due schede mostrano gli avvisi dei file saltati), AIMPRO PLAYLISTS, MY PLAYLISTS; ricerca per nome, categoria e descrizione
  (senza badare a maiuscole e accenti), ordine (categoria, titolo, preferiti); ogni riga ha stella, play, nome,
  categoria, record e "+" per aggiungerla a una playlist. Un clic sceglie lo scenario, due lo giocano. In fondo
  dimensione e velocità dei bersagli; nelle playlist il nome di una nuova.
- Leaderboards a destra in alto: i propri giri sullo scenario scelto, dal migliore, con giri, mediana e percentile
  dell'ultimo giro; "Standard runs only" tiene solo quelli che fanno record.
- Playlist a destra in basso: quella in corso o quella aperta (all'inizio il Warmup), coi giri fatti, le voci con
  DONE o il conto, indietro, ferma o parti, avanti, ordine casuale, ricomincia e modifica (toglie voci dalle
  proprie). Le playlist di aimpro sono Warmup e una per categoria; le proprie stanno in `config.toml` (al più 50,
  60 voci ciascuna) e si copiano da quelle di aimpro. Un giro conta solo sullo scenario di turno; le voci di
  scenari che non ci sono più si saltano. Nel riepilogo c'è "Prossimo: …" per lo scenario dopo. Il cestino di una propria playlist chiede un secondo clic.

I preferiti stanno in `config.toml` (`preferiti`, una lista di
id). Al primo avvio, senza `config.toml`, una pagina sola chiede gioco, sensibilità e DPI; poi
`primo_avvio_fatto = true`, e un `config.toml` di prima senza il campo la salta.

## Lo storico dei giri

Un file TOML per giro in `%APPDATA%\aimpro\storico\`, scritto in `fine_giro` dopo il present dell'ultimo frame
(prima in `<nome>.toml.nuovo`, poi rinominato). Il nome è `AAAAMMGG-hhmmss-mmm-<scenario>.toml` (ora locale; se
esiste già, `-2`, `-3`…; dell'id nel nome restano solo lettere e cifre ASCII e `-`, il resto diventa `_`). Il banco non
scrive nello storico.

```toml
formato = 2                     # versione del formato; un file con un numero più alto si salta
scenario = "scatto"             # id dello scenario: record e statistiche sono per id
data = "2026-11-22 14:00:34"    # ora locale di fine giro
istante_ms = 1795352434530      # ms dal 1970 in UTC: l'ordine dei giri
durata_s = 30.0
colpi = 88
errori = 0
precisione = 1.0                # colpi / clic, fra 0 e 1; manca se non ci sono clic
tempo_medio_ms = 338.28         # manca se non ci sono colpi
overshoot = 89                  # tutti, anche sul bersaglio rimasto in campo alla fine
punteggio = 88.0                # i colpi, o nel tracking la percentuale (0-100); nel formato 1 manca: sono i colpi
tracking = 0.62                 # solo negli scenari di tracking: la frazione del giro sulla sfera, tasto premuto

[impostazioni]                  # quelle con cui si è giocato il giro
gioco = "cs2"                   # cs2, valorant, apex, overwatch2, destiny2, marathon, cm360
sensibilita = 1.25              # con la sensibilità a caso e un valore solo nel giro: quella usata
cm_360 = 41.56                  # coerente con sensibilita
fov = 90.0
dpi = 800.0
vsync = false
limite_fps = 0                  # 0 = nessun limite
versione = "0.1.0"              # versione di aimpro
moltiplicatore_y = 0.8          # solo se non è 1: la sensibilità verticale sull'orizzontale

[impostazioni.a_caso]           # solo se il giro è stato giocato con la sensibilità a caso
entro_pct = 15.0                # ±N%
base = 1.25                     # la sensibilità del menu
minima = 1.13                   # la più bassa e la più alta usate (uguali con un valore solo)
massima = 1.13
valori = 1                      # quanti valori nel giro

[parametri]                     # dimensione e velocità dei bersagli; nel formato 1 manca: standard
dimensione = 1.0
velocita = 1.0

[[bersagli]]                    # uno per bersaglio colpito, in ordine (al più 1024)
tempo_ms = 297.44               # dal colpo prima (con una sfera sola, dalla comparsa)
distanza_gradi = 24.78          # dal bersaglio precedente
overshoot = 1
orizzontale_gradi = -20.5       # spostamento dal precedente, positivo a destra (manca nei giri di prima)
verticale_gradi = 11.0          # positivo in alto; la direzione è quella dello spostamento più lungo
```

All'avvio un thread legge tutti i file, mentre la finestra si apre (il primo che serve lo storico, a fine giro o
nelle Statistiche, lo aspetta); uno rovinato (o di un formato più nuovo, o senza i campi obbligatori) si salta e
si conta, e la schermata Statistiche lo dice. I file del formato 1 si leggono ancora. In memoria i giri restano senza
i bersagli. Il record di uno scenario è il punteggio del suo giro migliore fra quelli coi parametri standard e senza la
sensibilità a caso; "nuovo
record" quando un giro lo supera (pareggiarlo no; il primo giro di uno scenario è record se ha punteggio più di
zero). Uno scenario nuovo usa un suo `scenario = "<id>"` e gli stessi campi; campi in più vanno
aggiunti con un valore predefinito (`#[serde(default)]`), così i file vecchi si leggono ancora; un cambio che i
file vecchi non reggono alza `formato`.

## Come si prova

```
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                      # 278 test: scenari, bersagli in metri e convertitore, giro, tracking, shader, home, sensibilità e variazione, impostazioni, mirino, colori, suoni, menu, visuale, registro, storico, statistiche, misure, tempo, aggiornamento, soglie del banco
cargo run --release             # il gioco, a schermo intero (Esc pausa, F3 pannello della latenza)
cargo run --release -- --finestra            # in una finestra normale
cargo run --release -- --bench --secondi 15  # il banco: misura da solo ed esce, scrive misure\bench-<ora>.md
cargo run --release -- --avvio avvio.csv     # misura un avvio: esce al primo frame del menu, aggiunge una riga al CSV
cargo run --release -- --converti <sce> <uscita>  # converte i .sce di KovaaK's ed esce (rapporto.md coi saltati)
```

Il banco prende lo schermo intero per circa due minuti e simula il mouse con `SendInput` solo quando aimpro è in
primo piano. Ogni fase di giro riparte da capo se la finestra perde il primo piano. La fase "giro, vsync spento,
suoni accesi" tiene accesi i suoni (ogni clic simulato, uno ogni 250 ms, ne fa partire uno) e controlla che siano
partiti; le altre fasi li tengono spenti, come la sensibilità a caso. La fase "giro, vsync spento, un clic ogni
10 ms" misura clic→present su più di mille clic (la colonna dice quanti) ed è NON VALIDA con meno del 90% dei clic
attesi: con un clic ogni 250 ms le mediane delle altre fasi stanno su circa 60 clic. Banco del 25/11/2026, stesso PC, prima e
dopo la task dell'aspetto (`verifiche\aimpro-20261122-aspetto\banco\prima-2.md` e `dopo-2.md`): count→present
vecchio nel giro a vsync spento 0,33 / 0,65 ms prima e 0,33 / 0,60 dopo (mediana / 99°), coi suoni accesi
0,31 / 0,50; 0 allocazioni di aimpro nel frame in tutte le fasi. Accanto al file dei risultati
scrive `*.fasi.csv` con gli istanti QPC di ogni fase, per tagliare il CSV di PresentMon sulle stesse fasi.

Le pagine della home hanno le loro fasi, ferme e col mouse sopra: il menu (la home con gli scenari), la home con le
playlist e le statistiche. Nelle statistiche il banco apre 1wall6targets TE e carica in memoria 300 giri sintetici negli ultimi 30 giorni (lo
storico del banco è vuoto e non si scrive), così la pagina che si misura ha grafici, elenco e punti deboli.

La prima fase è "avvio": dalla creazione del processo al primo frame del menu presentato, con le tappe in mezzo
(file del banco). `aimpro --avvio <csv>` misura invece l'avvio vero (con lo storico, gli scenari dell'utente e il
controllo degli aggiornamenti) ed esce al primo frame del menu; `verifiche\aimpro-20261122-consumi\ricerca\avvii.ps1`
lo lancia una volta su una copia nuova dell'.exe e 12 volte a cache calda, `avvii.py` fa mediana e massimo per tappa.
Il 05/12/2026 su questo PC: 477 ms di mediana (massimo 486) a cache calda e 706 ms al primo avvio; da solo, l'avvio
di DirectX 12 nei driver ne prende circa 207 (wgpu apre un dispositivo su ogni scheda per sceglierne una), il primo
frame del menu con i caratteri di egui 123, la finestra 31.

Per provare storico e statistiche senza toccare quelli veri si avvia aimpro con `APPDATA` puntato a una cartella di
prova (lo storico e le impostazioni stanno lì dentro, in `aimpro\`).

Il gioco col mouse vero e la sensazione al tatto li prova Carlo: i tester del browser non possono.

### Soglie di consumo (dal 25/11/2026): ogni PR le rispetta

Il banco controlla in ogni fase memoria, CPU e lavoro del frame contro una soglia (`Soglia` in `banco.rs`): una
fase oltre soglia esce NON VALIDA, con la misura e la soglia nelle note, e il file del banco ha la tabella "Consumi
contro le soglie". **Ogni PR che cambia il programma lancia il banco e lo porta con tutte le fasi valide.** Se una
funzione nuova deve consumare di più, la soglia si alza nella stessa PR, con il perché qui sotto; una pagina o uno
stato nuovo (una pagina, una scheda) entra nel banco con le sue fasi (ferma e col mouse sopra) e le sue soglie.

Misurate su questo PC (240 Hz, schermo intero senza bordi) in cinque banchi del 25/11 (task dei consumi,
`D:\dev\verifiche\aimpro-20261122-consumi\ricerca\banco\`); le soglie stanno circa il 40% sopra il valore più alto
visto. CPU = processo a cicli, in percentuale di un core; lavoro del frame = mediana, dalla lettura del mouse al
ritorno di `present`.

| fase | misurato il 25/11 | soglia |
|---|---|---|
| ogni fase: memoria (set di lavoro privato a fine fase) | 57,6-63,3 MB; il 05/12 53,6-65,1 MB, il massimo con le statistiche piene | 70 MB |
| avvio, dalla creazione del processo al primo frame del menu | fase del banco 580 ms; `--avvio` 477-486 ms a cache calda, 706 al primo avvio (05/12) | 1000 ms, circa il 40% sopra il primo avvio |
| menu fermo, riepilogo, home con le playlist ferma, statistiche ferme, pausa, ridotta a icona: CPU | 0,1-0,7% | 1% |
| menu col mouse sopra: CPU | 3,7-4,6% | 8% |
| home con le playlist col mouse sopra: CPU | 4,9% (05/12) | 8% |
| statistiche col mouse sopra: CPU | 3,5-4,2% | 8% |
| giro col vsync: CPU | 7,8-8,1% | 13% |
| giro col limite pari agli Hz dello schermo: CPU | 12,5-13,0% | 18% |
| giro col limite al doppio degli Hz: CPU | 23,2-23,9% | 30% |
| giro senza limite: CPU | 67-70% | nessuna: un core pieno è la scelta della latenza più bassa |
| ogni fase di giro (anche suoni, clic fitti e gli altri cinque scenari): lavoro del frame | 0,181-0,212 ms | 0,30 ms (0,35 col pannello F3, 0,40 col vsync acceso: core lento e, dal 06/12, 6 sfere) |

Le soglie di CPU delle fasi col limite valgono solo a 240 Hz (±5), dove sono state misurate: su uno schermo con
un'altra frequenza il banco scrive la CPU di quelle fasi senza confronto e non le rende NON VALIDE per la CPU.
Banco del 05/12/2026 sul codice di questa tabella: tutte le fasi valide e sotto soglia
(`verifiche\aimpro-20261122-consumi\soglie-0512\`).

## Misure

Misurate il 21/11/2026 su questo PC: AMD Ryzen 7 9800X3D (16 core logici), NVIDIA GeForce RTX 4070 SUPER (driver
32.0.16.2101), 32 GB, Windows 11 Pro build 26200, schermo 1920x1080 a 240 Hz, schermo intero esclusivo.

### Dal programma (`aimpro --bench --secondi 15`, mouse simulato a 1000 Hz)

Il banco gira da solo, senza clic: chiede da sé il primo piano per la sua finestra, entra nel giro, nel giro tiene
il cursore di Windows fermo al centro (il Raw Input riceve comunque i count) e alla fine lo rimette dov'era. A fine
fase controlla di aver misurato davvero quello che dice il nome: stato del programma (giro, menu, riepilogo, pausa,
icona), finestra in primo piano, cursore bloccato, presentazione giusta, frame del giro misurati, movimenti mandati
almeno al 90% e visti dal Raw Input almeno al 90%. Se un controllo non passa, la riga esce "NON VALIDA" con il
motivo nelle note, e qui non si riporta. Nella fase "menu, mouse in movimento" i movimenti arrivano alla finestra
come messaggi, senza muovere il cursore.

Tempi in ms. "count→present" va dall'istante QPC dell'evento del mouse al ritorno di `present`: "vecchio" è il
primo evento entrato nel frame, "recente" l'ultimo. Non comprende la coda della scheda video né la scansione dello
schermo: quelle le misura PresentMon. Frame time e count→present vecchio: mediana / 99° / 99,9° percentile /
massimo; le altre colonne mediana / 99°. Ogni anello tiene gli ultimi 65 536 campioni (circa 24 s a 2700 fps).
Tutte le fasi valide.

| fase | fps | frame time | jitter (dev. std) | count→present vecchio | count→present recente | clic→present | CPU (tempo / cicli) |
|---|---|---|---|---|---|---|---|
| vsync spento, senza limite | 2619 | 0,35 / 1,30 / 1,64 / 2,97 | 0,177 | 0,45 / 1,40 / 1,80 / 3,02 | 0,44 / 1,13 | 0,73 / 1,37 | 65% / 66% |
| vsync acceso (Fifo) | 239 | 4,17 / 4,57 / 8,34 / 12,61 | 0,237 | 3,94 / 4,41 / 7,90 / 12,09 | 0,79 / 1,34 | 3,01 / 4,22 | 7% / 10% |
| vsync spento, limite 240 fps | 240 | 4,17 / 4,55 / 4,63 / 4,66 | 0,101 | 3,97 / 4,42 / 4,79 / 6,48 | 0,76 / 1,44 | 0,54 / 4,58 | 12% / 14% |
| vsync spento, limite 480 fps | 480 | 2,08 / 2,44 / 2,58 / 2,62 | 0,087 | 1,85 / 2,39 / 2,72 / 3,41 | 0,74 / 1,43 | 0,61 / 2,26 | 46% / 25% |
| vsync spento, pannello F3 aperto | 2715 | 0,33 / 1,32 / 1,83 / 3,04 | 0,185 | 0,43 / 1,44 / 1,89 / 3,10 | 0,43 / 1,11 | 0,85 / 1,38 | 68% / 67% |

Sul PC girano anche altri programmi, quindi le code cambiano da un giro all'altro: count→present vecchio a vsync
spento ha avuto mediana 0,43-0,45 ms e 99° percentile 1,20-1,40 ms nei due giri da 15 s di oggi (`bench-15s.md`, e
`bench-presentmon.md` con PresentMon acceso), e mediana fino a 0,51 ms e 99° fino a 2,16 ms nei giri corti di prova
da 2-3 s.
Il file completo di ogni giro sta in `misure\` (ignorata da git).

Consumi fuori dal giro (21/11; quelli dopo la task dei consumi sono nella tabella "Consumi prima e dopo" qui
sotto): menu fermo 0,1% di CPU e nessun frame dopo il primo; menu con il mouse che si muove sopra 222 frame al
secondo (allora al massimo uno per refresh dello schermo) e 10-18% di CPU; riepilogo e pausa sotto l'1%;
finestra ridotta a icona 0,1% e nessun frame. Nel giro con PresentMon del 21/11, con il mouse vero di Carlo che si
muoveva sopra il menu, il menu era arrivato a 1214 frame al secondo e al 31% di CPU: qualcosa chiedeva ridisegni
oltre il limite. La causa precisa non l'ho riprodotta col banco; ora il frame del menu parte solo da
`RedrawRequested` e lì c'è il limite (dal 22/11 60 frame al secondo), quindi nessuna richiesta, di Windows o di
egui, lo può superare. Il banco lo controlla nella fase "menu, mouse in movimento": oltre il 105% del limite la fase
è NON VALIDA. CPU del processo, senza il
thread che simula il mouse, sul tempo della fase (100% = un core intero), misurata in due modi perché nessuno è
esatto da solo: a tempo (`GetProcessTimes`, aggiornato a scatti di 15,6 ms: con il limite a 480 fps dà 46% contro
25%) e a cicli (`QueryProcessCycleTime`, convertiti con la frequenza calibrata a pieno carico, quindi un po' più
bassa del vero se il core rallenta).

Allocazioni nel frame del giro, da `get_current_texture` al ritorno di `present`: 0 del codice di aimpro e 68 dentro
wgpu (vista della texture, encoder, render pass, submit, present; erano 83 prima della task dei consumi del 22/11),
contate dal banco con un allocatore che conta.
Col pannello F3 aperto se ne aggiungono circa 1,5 per frame in media: una dentro il disegno di egui e il resto nel
pannello, che si ricalcola 4 volte al secondo dopo il present.

Cosa costa il limite di fps (banco del 22/11 dopo la task dei consumi, `misure\dopo-2.md`): il movimento più
recente arriva a `present` in circa 0,72 ms con qualunque limite (0,37 senza), ma un evento può aspettare fino a un
frame intero prima di essere letto, quindi il ritardo del primo evento del frame cresce con il periodo: count→present
vecchio, mediana / 99°, 0,37 / 0,96 ms senza limite, 1,83 / 2,84 a 480 fps, 3,90 / 4,38 a 240 fps. In cambio la CPU
(a cicli) scende da circa il 64% di un core al 21% (480 fps) o al 12% (240 fps). Senza limite si gioca con il
ritardo più basso; il limite serve a chi vuole consumare meno. Col vsync il ritardo misurato fino a `present` è
simile a quello del limite a 240 fps (3,93 / 4,37 ms, 8,5% di CPU), ma col vsync il frame aspetta poi in coda il
refresh dello schermo: quella parte la vede solo PresentMon (4,00 ms in più, tabella qui sotto). I predefiniti
(vsync spento, nessun limite) restano una scelta di Carlo.

### Consumi prima e dopo (22/11/2026, task dei consumi)

Due banchi completi di fila, `--secondi 15`, tutte le fasi valide: "prima" è `main` dopo la task delle statistiche
con solo la misura della memoria aggiunta al banco (`misure\prima-2.md`), "dopo" il branch della task
(`misure\dopo-2.md`). Schermo intero senza bordi (le impostazioni di questo PC), 240 Hz. Memoria = set di lavoro
privato a fine fase, la colonna "Memoria" di Gestione attività. CPU = percentuale di un core, a cicli / a tempo
(quella a tempo va a scatti di 15,6 ms e col limite di fps sbaglia molto). In Gestione attività la CPU si divide
per i 16 core logici: 64% di un core è il 4% che si vede lì.

| stato | memoria prima | memoria dopo | CPU prima | CPU dopo | frame al secondo prima / dopo |
|---|---|---|---|---|---|
| menu fermo | 124,8 MB | 57,8 MB | 0,1% / 0,4% | 0,1% / 0,0% | 0 / 0 |
| menu, mouse che si muove sopra | 125,3 MB | 58,3 MB | 10,7% / 19,1% | 4,2% / 2,5% | 221 / 59 |
| pausa | 125,5 MB | 59,3 MB | 0,1% / 0,0% | 0,1% / 0,2% | 0 / 0 |
| riepilogo | 125,5 MB | 59,3 MB | 0,1% / 0,0% | 0,1% / 0,3% | 0 / 0 |
| giro, vsync spento, senza limite | 125,3 MB | 58,3 MB | 67,7% / 64,9% | 64,1% / 64,7% | 2763 / 3128 |
| giro, limite 240 fps | 125,2 MB | 58,2 MB | 13,0% / 0,3% | 12,4% / 7,7% | 240 / 240 |
| giro, limite 480 fps | 125,2 MB | 58,2 MB | 23,6% / 28,6% | 21,4% / 23,5% | 480 / 480 |
| giro, vsync acceso | 125,3 MB | 58,3 MB | 9,0% / 8,2% | 8,5% / 6,8% | 237 / 240 |

Nel giro senza limite, nello stesso giro di misura: count→present vecchio 0,43 / 1,10 / 1,63 / 2,33 ms prima e
0,37 / 0,96 / 1,47 / 2,20 dopo (mediana / 99° / 99,9° / massimo); lavoro del frame (dalla lettura del mouse al
ritorno di `present`) 0,184 ms di mediana dopo (il banco di prima non lo riportava; nei banchi corti era 0,236 ms
prima delle costanti immediate e 0,205 subito dopo); allocazioni dentro wgpu da 83 a 68 per frame, 0 del nostro
codice prima e dopo. La CPU senza limite resta quella: il frame costa meno, quindi se ne fanno di più (3128 al
secondo invece di 2763) e il core resta occupato uguale.

Da dove viene la memoria (tappe dell'avvio nel file del banco, set di lavoro privato):

| tappa | prima | dopo | perché |
|---|---|---|---|
| programma pronto | 4,2 MB | 3,2 MB | gli anelli di attesa e lavoro del frame sono lunghi quanto il pannello F3 (4096 campioni, non 65 536) |
| istanza DirectX 12 e scheda video | +22,2 MB | +20,2 MB | i driver: wgpu apre un dispositivo DX12 su ogni scheda (qui anche la Radeon integrata) per sceglierne una; non si evita da wgpu. I 2 MB in meno non vengono da una modifica, che qui non c'è: è la variazione da un avvio all'altro. Senza le modifiche dei consumi (un banco corto del 22/11 sul codice di prima delle statistiche, che non toccano DirectX) la tappa ha dato +20,7 MB; con le modifiche, sull'.exe della release v0.1.0-build.13, +21,8 MB |
| dispositivo DirectX 12 | +82,2 MB | +21,8 MB | con `MemoryHints::Performance` wgpu crea subito un blocco di memoria visibile alla CPU da 64 MB: con `MemoryUsage` i blocchi partono da 4 MB (-60 MB). L'heap dei descrittori era da 1 000 000 di voci, ora 16 384: -31 MB di memoria impegnata, il set di lavoro non cambia |
| swapchain, pipeline, egui | +3,9 MB | +1,9 MB | nessuna modifica qui: i 2 MB sono la variazione da un avvio all'altro. Senza le modifiche dei consumi, nello stesso banco corto, la tappa ha dato +1,9 MB; con le modifiche, sull'.exe della release, +3,7 MB |
| primo frame del giro e del menu | +10,9 MB | +9,4 MB | l'atlante dei caratteri di egui era largo quanto il lato massimo delle texture (16 384 pixel), ora 2048 (-1,5 MB) |

Dove va la CPU col limite di fps: il lavoro del frame è circa 0,19 ms (5% di un core a 240 fps); il resto è
l'attesa fino alla scadenza. Il timer ad alta risoluzione di Windows su questo PC si sveglia in ritardo a scatti di
circa 0,5 ms (misurato il 22/11 nel programma, due fasi col limite: da un terzo a metà dei risvegli oltre 0,2 ms, uno su otto o
su sei oltre 0,5 ms, fino a 1,1 ms),
quindi l'ultimo tratto, 0,5 ms prima della scadenza, si fa girando a vuoto. Un tratto più corto (provato: adattato
al ritardo visto) qui non scende, perché i ritardi alti sono frequenti; accorciarlo a forza farebbe arrivare più
frame in ritardo (frame pacing peggiore) e resta fuori, perché la latenza e il ritmo dei frame vengono prima. Il
tratto a vuoto costa circa il 7% di un core a 240 fps.

### Home KovaaK's e scenari nuovi, prima e dopo (06/12/2026)

`aimpro --bench --secondi 15`, "prima" è `main` c23f1e5, "dopo" il branch (`verifiche\aimpro-20261206-home-scenari\banco\`,
il "dopo" valido è `dopo-2`, rifatto a PC fermo: il primo girava insieme a due revisori). Il giro di base è ora
1wall6targets TE (6 sfere) invece di scatto (una). Count→present vecchio nel giro a vsync spento 0,57 / 1,50 ms prima
e 0,55 / 1,40 dopo (mediana / 99°), lavoro del frame 0,239 e 0,232 ms; gli scenari nuovi a vsync spento 0,53-0,54 /
1,38-1,42. Col vsync acceso il lavoro del frame è 0,283 ms prima (una sfera) e 0,322 dopo (sei sfere): da qui la
soglia di 0,40. Home con le playlist e il mouse sopra 5,6% di CPU (la libreria di prima 7,4%), ferma 0,1%; 0
allocazioni di aimpro nel frame in tutte le fasi.

### Scenari prima e dopo (25/11/2026, task degli scenari e della home)

Quattro banchi completi alternati, `--secondi 15`, tutte le fasi valide: "prima" è `main` eb3d118, "dopo" il branch
con scenari, home e punteggio dal vivo acceso. Count→present vecchio nel giro di scatto a vsync spento, senza limite
(mediana / 99° / 99,9°, ms):

| giro | prima | dopo |
|---|---|---|
| primo | 0,33 / 0,58 / 1,04 | 0,33 / 0,73 / 1,29 |
| secondo | 0,33 / 0,75 / 1,31 | 0,33 / 0,70 / 1,33 |

La mediana non cambia e il 99° sta nella stessa variazione da un giro all'altro (0,58-0,75 prima, 0,70-0,73 dopo).
Allocazioni del codice di aimpro nel frame: 0 prima e dopo, in ogni fase; dentro wgpu 68 per frame in tutte e due.
Gli scenari nuovi, a vsync spento: deriva 0,32 / 0,49, filo 0,31 / 0,49, guizzo 0,31 / 0,49, terna 0,32 / 0,50,
sciame 0,32 / 0,49 (mediana / 99°), circa 3900-4000 frame al secondo, 0 allocazioni di aimpro. I file stanno in
`verifiche\aimpro-20261121-scenari\banco\` sul PC di Carlo.

Dopo l'unione con aspetto (#14: colori, lampo, suoni), altri quattro banchi alternati la stessa sera: "prima" è
`main` fd94030, "dopo" il branch unito. Giro di scatto a vsync spento: 0,33 / 0,60 e 0,35 / 0,66 prima, 0,34 / 0,64 e
0,36 / 0,64 dopo (mediana / 99°); col vsync 3,87-3,88 / 4,38-4,39 in tutti e quattro. Tutte le fasi valide, 0
allocazioni di aimpro nel frame, anche nella fase coi suoni e negli scenari (0,32-0,33 / 0,51-0,55).

### Da PresentMon (22/11/2026, PresentMon 2.6.0 insieme a `aimpro --bench --secondi 15`)

PresentMon (Intel, open source) legge gli eventi di Windows e vede cosa succede dopo `present`: quando l'immagine
arriva davvero sullo schermo e quanto lavora la scheda video. Va lanciato come amministratore:
`strumenti\presentmon.ps1` scarica la 2.6.0 dalla release ufficiale, ne controlla la firma (deve essere di Intel),
lo fa girare insieme al banco e salva anche i suoi messaggi in `misure\`; poi
`python strumenti\presentmon_fasi.py misure\presentmon.csv misure\bench-presentmon.fasi.csv` fa il riassunto per
fase (ogni riga va nella fase in cui è avvenuto il present, `TimeInQPC`). Nel giro di misura tutte le fasi del
banco sono risultate valide.

Tempi in ms, mediana / 99° percentile. "present→schermo" è `MsUntilDisplayed`, dalla chiamata a `present` al
momento in cui l'immagine entra nello schermo; GPU = somma di `MsGPUBusy` sulla durata della fase.

| fase | present al secondo | modalità | present→schermo | GPU |
|---|---|---|---|---|
| vsync spento, senza limite | 1911 | Hardware: Independent Flip | 0,18 / 1,15 | 47% |
| vsync acceso (Fifo) | 239 | Hardware Composed: Independent Flip | 4,00 / 4,05 | 25% |
| vsync spento, limite 240 fps | 240 | Hardware: Independent Flip | 0,74 / 3,09 | 24% |
| vsync spento, limite 480 fps | 475 | Hardware: Independent Flip | 0,25 / 2,04 | 21% |
| vsync spento, pannello F3 aperto | 1901 | Hardware: Independent Flip | 0,16 / 4,68 | 45% |
| menu, mouse in movimento | 221 | Hardware: Independent Flip | 0,25 / 3,44 | 12% |

A vsync spento la presentazione è "Independent Flip" in hardware: l'immagine va allo schermo senza passare dal
compositore di Windows, e arriva in 0,18 ms di mediana. Col vsync aspetta il refresh, circa 4 ms in più a 240 Hz.
A vsync spento, nello stesso giro, il programma ha contato 2676 frame al secondo e PresentMon 1911 present al
secondo: a queste frequenze PresentMon non registra tutti gli eventi (dedotto dal confronto), quindi i suoi
percentili a vsync spento si basano su una parte dei frame. Col vsync e col limite a 240 fps i due conti
coincidono; col limite a 480 fps sono 475 contro 480.

Il ritardo dal mouse all'immagine, sommando le mediane (dedotto, non misurato in un pezzo solo): count→present del
banco più present→schermo di PresentMon, cioè circa 0,6 ms a vsync spento (0,43 + 0,18) e circa 7,9 ms col vsync
(3,92 + 4,00). Restano fuori la scansione dello schermo (fino a 4,17 ms dall'alto in basso a 240 Hz) e il tempo
interno del monitor e del mouse: quelli si misurano solo da fuori, per esempio filmando mouse e schermo con lo slow
motion del telefono.

Limite dichiarato: la latenza input→fotoni e clic→fotoni di PresentMon (`MsAllInputToPhotonLatency`,
`MsClickToPhotonLatency`) col mouse simulato dal banco non si misura. PresentMon la ricava dagli eventi di input
che Windows registra per la finestra, e i movimenti mandati con `SendInput` e letti dal Raw Input non ci finiscono:
nel giro di misura c'è un solo campione, nel riscaldamento, su circa 77 000 frame registrati fra riscaldamento e
fasi di giro (nel primo giro del 21/11, a vsync spento, erano 552 su 28 634, con valori incoerenti fino a
centinaia di ms per i clic). Per questo il ritardo totale qui sopra è una somma; una misura fino ai
fotoni in un pezzo solo richiede il mouse vero.

## Come si consegna

Il percorso è quello di casa (`~/.claude/skills/start/repo.md`): un worktree per task da `origin/main`, PR su
`main`, revisione prima del primo push, CI verde, merge con squash, release e verifica dal vivo.

- **CI** (`.github/workflows/ci.yml`): su ogni PR e su `main`, su `windows-latest`: `cargo fmt --check`, clippy con
  `-D warnings`, `cargo test`, build release; l'.exe e il suo SHA-256 come artefatto.
- **Build nell'.exe**: il job `controlli` compila con `AIMPRO_BUILD` = numero della run, lo stesso del tag della
  release: è quello che l'app confronta per sapere se c'è un aggiornamento.
- **Release**: dopo ogni merge su `main` il job `release` pubblica su GitHub una release `v<versione>-build.<numero>`
  con `aimpro.exe` e `aimpro.exe.sha256`. Si verifica dalla pagina delle release, scaricando l'.exe e avviandolo.
  L'eseguibile non è firmato: Windows mostra l'avviso SmartScreen ("Ulteriori informazioni", poi "Esegui comunque").
- **Commit**: con l'indirizzo noreply di GitHub, mai l'email di Carlo (il repo è pubblico):
  `git -c user.email=243202532+Carlo-Falanga@users.noreply.github.com commit ...`, e nel merge squash
  `gh pr merge <PR> --squash --delete-branch --author-email 243202532+Carlo-Falanga@users.noreply.github.com`.

Il repo è pubblico: niente segreti, chiavi o dati personali nei file e nei commit.
