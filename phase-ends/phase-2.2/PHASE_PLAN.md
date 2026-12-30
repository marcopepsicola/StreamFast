# Phase 2.2 — Ripresa affidabile: far partire subito il video, salvare il punto e verificare gli aggiornamenti        (implements GENERATION_PLAN.md phase 2.2)
Milestone: un clic in Continua a guardare porta dritto al video senza mostrare l'elenco delle versioni; se chiudo l'app a forza, alla riapertura il titolo riparte al massimo pochi secondi prima; lo sviluppatore lo controlla sulla propria istanza con i punti del Context
Approved: 2026-12-29   Planner: claude-sonnet-5-6/medium   Plan-hash: 9766e1aa87b821bf081a4a669d15b05fa7829c8435a6649258ffc04d408f1a12

## Context

Situazione letta nel repo il 2026-12-29 (commit `edb8355`):

- Lo sviluppatore, sull'elenco delle versioni che lampeggia prima del video: "non farla aprire". Oggi, se l'elenco non è già in memoria, il clic apre la finestra delle versioni e aspetta il server (`src/ui.rs:1307-1310`). Quando l'elenco arriva, il video parte solo se quella finestra è ancora aperta (`:1755-1757`). Nasconderla e basta impedirebbe l'avvio.
- Il punto raggiunto sta solo in memoria (`resume_positions`, `src/ui.rs:260`). Parte verso il server quando si chiude il video o l'app nel modo normale (`:5613`, `:5875`). Un crash o "Termina attività" lo perde (I19).
- L'aggiornamento scaricato viene installato se non è vuoto (`src/updater.rs:188`): nessun controllo del contenuto. GitHub calcola lo SHA-256 di ogni file di release al caricamento e lo pubblica nel campo `digest`; il campo può essere nullo (R2.2-004).
- Vincoli ereditati: L1 (mai chiamate sincrone a mpv, sostituzione dell'exe e nomi dei file di release intatti), L2 (nessun indirizzo, token o password in file, log, errori, test; test e agenti mai sull'istanza reale), codice nuovo in file nuovi, nessuna attesa sul thread dell'interfaccia, testi in italiano. Unica libreria nuova ammessa: `sha2`, già in `Cargo.lock`.
- Coder: solo `opencode-go/deepseek` (R1). Se fallisce: trovare la causa, correggere il brief, ritentare 2 volte; poi `blocked`.
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash. Oggi `cargo test` passa con 215 test.
- Nessuna release in questa fase: la versione intermedia esce dopo la 2.3 e il numero resta 1.2.0.

### Prova dello sviluppatore (Claude la presenta alla domanda di chiusura, con il percorso dell'exe di T6)

Prima chiudere la StreamFast aperta, poi avviare l'exe di prova.

1. In "Continua a guardare" clicca un film e un episodio già visti con StreamFast: si passa dritti alla schermata del video, senza vedere l'elenco delle versioni.
2. Clicca un altro titolo e premi subito "Annulla": torni alla Home e il video non parte più da solo.
3. Guarda un film per un paio di minuti, segna il minuto, poi chiudi StreamFast da Gestione attività con "Termina attività". Riaprila: il film è in "Continua a guardare" e riparte al massimo pochi secondi prima.
4. Rimasti dalla fase 2.1, mai riferiti: scorrendo la Home ci sono tutti i cataloghi attivi, nell'ordine del pannello, ed "Easy TV" non c'è.
5. Dalla 2.1: "Film", "Serie TV" e i due "More Like This" compaiono o no? Va bene in entrambi i casi, serve saperlo.
6. Dalla 2.1: nelle pagine Film e Serie i titoli continuano ad arrivare fino in fondo.
7. Dalla 2.1: nella scheda di un film i titoli simili restano dentro il riquadro, e "Filtra versioni..." è centrato in altezza.

## Rationale

- Ordine: prima la schermata di avvio (T1), poi il punto salvato sul disco (T2), inviato al server (T3) e recuperato alla riapertura (T4). L'aggiornamento (T5) è indipendente. T6 prova tutto insieme.
- Schermata di avvio: un segnale proprio, "questo titolo deve partire", prende il posto di "la finestra è aperta". "Annulla" ed Esc lo spengono. La stessa schermata resta fino al primo fotogramma, così tra ricerca e caricamento l'immagine non cambia.
- L'elenco si apre quando non c'è una versione da far partire: quella ricordata non esiste più, la ricerca fallisce, oppure il titolo non è mai stato visto con StreamFast e l'avvio automatico è spento (Developer decides).
- Disco e server insieme. Il server serve agli altri dispositivi ed è già la fonte di "Continua a guardare"; il file locale copre il caso in cui la rete manca o il crash arriva tra due invii.
- Il file locale è una nota provvisoria, non un secondo archivio: contiene solo i punti che il server non ha ancora confermato. Quando la chiusura è confermata, la voce si toglie. Sostituisce la scelta della fase 1.4 (T5) "nessun file locale", come approvato con il piano della generazione.
- Ogni 5 secondi sul disco, ogni 10 al server. Il primo numero dà i "pochi secondi" della milestone; il secondo sta nella cadenza di 5-10 secondi citata nel codice di AIOStreams (R2.2-004). Sono due costanti.
- Prima del primo invio periodico si manda `/Sessions/Playing`. Le due ricerche non concordano sul caso senza apertura: R1.4-003 dice che il punto non viene registrato, R2.2-004 che lo è. Con l'apertura funziona in entrambi i casi, ed è ciò che fanno i client Jellyfin.
- Alla riapertura il punto locale vale solo se il server è rimasto a ciò che l'app sapeva. Se nel frattempo il titolo è andato avanti su un altro dispositivo, vince il server.
- Impronta mancante uguale a impronta sbagliata: non si installa e un messaggio manda alla pagina delle release. Installare lo stesso renderebbe il controllo aggirabile.
- L'impronta arriva dallo stesso GitHub del file: protegge da scaricamenti rotti o alterati lungo la strada, non da un account GitHub violato. Per quello servirebbe una firma: fuori da questa fase.
- Il controllo vale dal primo aggiornamento fatto da una versione che lo contiene: chi passa dalla 1.2.0 alla versione intermedia scarica ancora senza controllo.
- Lo scaricamento di libmpv resta com'è: cerca un file che nessuna release contiene, quindi oggi risponde sempre con un messaggio (R2.2-002).
- Con un indirizzo Stremio non cambia nulla: non c'è un server che tenga il punto, e l'app non lo riceve (`src/aiostreams.rs:473`).

## Interfaces

Letti nel codice al commit `edb8355` (R2.2-001, R2.2-002, R2.2-003, più la lettura diretta dei punti principali).

Avvio da Continua a guardare, `src/ui.rs`:
- clic: `:3457-3461` imposta `play_from_resume = true`; `:3679-3693` chiama `load_streams_from`
- `fn load_streams_from(&mut self, media_type: &str, item_id: &str, label: &str, year: &str, from_resume: bool, ctx: &egui::Context)` `:1263-1341`: con elenco in memoria chiama subito `open_and_play` o apre la finestra; senza `client` esce in silenzio `:1301`; ramo `from_resume` `:1307-1310` (`resume_start_item_id = Some`, `show_versions_modal = true`); se la richiesta è già in corso esce `:1320-1322`
- `WorkerMsg::StreamsLoaded { gen, item_id, res }` `:1746-1837`: `is_resume_start = was_resume_start && show_versions_modal && versions_item_id == item` `:1755-1757`; errore: `streams_error = Some("Impossibile caricare le versioni. {e}")` `:1828-1830`
- `resume_start_item_id: Option<String>` `:313`; azzerato a `:1273`, `:1753`, `:4562` (quando la finestra è chiusa)
- `fn start_index(streams: &[StreamVersion], last: Option<&LastVersion>, auto_play_first: bool, from_resume: bool) -> Option<usize>` `:6499`; `None` se la versione ricordata non c'è più, anche con l'avvio automatico acceso
- `fn open_and_play(&mut self, stream: &StreamVersion, idx: Option<usize>)` `:1361-1416`: `view = View::Player`, chiude le finestre, imposta `pending_start_secs` e `active_playback_item_id`
- `fn render_player(&mut self, ctx: &egui::Context, status: &PlayerStatus)` `:4960`: spazio, frecce, F, M ed Esc `:4979-5012`; attesa con "Caricamento video..." `:5101-5169`; uscita `:5595-5610`
- `fn render_versions_modal(&mut self, ctx: &egui::Context)` `:4559`; scelta della vista in `update` `:5839-5851`
- `fn load_backdrop(&mut self, item: &CatalogItem, ctx: &egui::Context)` `:1197`; `backdrop_textures: HashMap<String, TextureHandle>` `:275`. Per i titoli di Continua a guardare lo sfondo non viene chiesto da nessuno: usare quello se c'è, altrimenti il poster
- `CatalogItem` `src/types.rs:91-106`: `name`, `poster`, `backdrop: Option<String>`, `resume_position_secs: Option<f64>`; nessun campo stagione o episodio

Punto di visione, `src/ui.rs`:
- `fn poll_player(&mut self, ctx: &egui::Context) -> PlayerStatus` `:1851-1900`: gira a ogni fotogramma; la ripresa si applica una volta sola a `:1884-1895` con un `seek` asincrono; ridisegno ogni 16 ms solo in `Loading` e `Playing`
- `resume_positions: HashMap<String, f64>` `:260`; `pending_start_secs: Option<f64>` `:321`; `active_playback_item_id: Option<String>` `:320`; `stop_reports: Vec<Receiver<()>>` `:323`
- `fn close_playback_and_report(&mut self, status: &PlayerStatus, refresh_resume_row: bool, ctx: Option<&egui::Context>)` `:5613-5663`: un thread chiama il server e poi segnala su `stop_reports`
- `fn on_exit(&mut self, gl: Option<&eframe::glow::Context>)` `:5863`: aspetta gli invii al massimo 5 s
- `fn load_continue_watching(&mut self, ctx: &egui::Context)` `:920-939`; `WorkerMsg::ResumeLoaded { gen, profile_id, res }` `:1564-1586` svuota e riempie `resume_positions`
- rimozione e "già visto" tolgono il punto `:5775`, `:5784`; Disconnetti in due posti `:2346-2356`, `:2723-2728`
- `PlayerStatus { state, position_secs: f64, duration_secs: f64, tracks }` `src/types.rs:221-226`; `PlaybackState { Idle, Loading, Playing, Paused, Ended, Error(String) }` `:193-201`
- `MediaPlayer::status(&mut self) -> PlayerStatus` `src/player/mod.rs:26`: con mpv legge valori già osservati, mai una chiamata sincrona

Client, `src/aiostreams.rs`:
- `pub fn report_playback_stopped(&self, item_id: &str, position_secs: f64, duration_secs: f64) -> Result<(), String>` `:467-500`: `POST {base}/Sessions/Playing/Stopped`, corpo `ItemId`, `PositionTicks` (secondi x 10.000.000), `RunTimeTicks`; non fa nulla se l'indirizzo non è Jellyfin o la posizione è sotto 1 s
- `fetch_continue_watching(Option<&str>)`; `jf_session_for_profile(Option<&str>)` `:1121`; errori con `HttpError::from_ureq(e).into_string()`
- Server: `/Sessions/Playing` apre la sessione, `/Sessions/Playing/Progress` accetta `PositionTicks`, `IsPaused`, `RunTimeTicks`, nessun intervallo minimo; gli avanzamenti nei 30 s dopo uno stop vengono scartati; una sessione mai chiusa conserva l'ultimo punto (R2.2-004)

Cache, `src/cache.rs`:
- `cache_dir() -> Option<PathBuf>` `:16`; modello da seguire: `LastVersions = BTreeMap<profilo, BTreeMap<titolo, LastVersion>>` `:274`, `load_last_versions_in(dir: &Path)` `:277`, `save_last_versions_in(dir: &Path, map)` `:292` (scrittura diretta, non atomica), `clear_last_versions_in(dir: &Path)` `:308`
- in `src/ui.rs` la cartella iniettabile per i test si fa come `catalogs_dir: Option<PathBuf>` `:267`: `None` nei test e nelle modalità dimostrative

Aggiornamento, `src/updater.rs`:
- `pub struct UpdateInfo { pub version: String, pub download_url: String, pub asset_name: String }` `:12-17`; `struct ReleaseDto { tag_name: String, assets: Vec<AssetDto> }` `:19`; `struct AssetDto { name: String, browser_download_url: String }` `:26-30`
- `pub fn check_for_update() -> Result<Option<UpdateInfo>, String>` `:76`, indirizzo fisso `:9-10`; `pub fn download_and_install(info: &UpdateInfo) -> Result<String, String>` `:175`: tutto in memoria, controllo "vuoto" `:188`, scrittura da `:191` (macOS) e `:215` (Windows, Linux), poi `process::exit(0)` `:275`
- errore mostrato da `WorkerMsg::UpdateFinished(Err)` come "Errore update: {err}" `src/ui.rs:1481-1487`
- `sha2` 0.11.3: `use sha2::{Digest, Sha256}`, `Sha256::digest(&bytes)`. Il risultato non sembra offrire la stampa esadecimale (`LowerHex` non trovato in `hybrid-array` 0.4.16): scrivere i byte uno a uno con `{:02x}`

Aiuti per i test, `src/ui.rs`: `MockPlayer`, `MockLog` `:7242-7345`; `make_test_app(Box<dyn MediaPlayer>)` `:7348`; `open_resume_card(ListArrivalPath, auto_play: bool, Option<LastVersion>)`, `deliver_streams`; `MockJfPlaybackServer` `:13153` (risponde a `Stopped`, 404 a `/Sessions/Playing` e a `Progress`); `make_jf_playback_app` `:13360`; `click_card_and_wait_player` `:13393`

## Cookbook

- C0002: elenco versioni ancora in caricamento senza rete (T1)
- C0009: provare che il punto di visione resta dopo la chiusura (T2, T3, T4)
- C0004: provare quale indirizzo viene chiesto al server (T3)
- C0005: provare che gli errori non mostrano indirizzo, uuid o password (T3, T5)

## Research

- R2.2-001: dal clic in Continua a guardare al video, con i test esistenti
- R2.2-002: aggiornamento, dallo scaricamento alla sostituzione dell'exe
- R2.2-003: punto di visione, player, client, cache e server finti
- R2.2-004: impronte dei file di release su GitHub, `sha2` 0.11, avanzamento sul server AIOStreams
- R1.4-003: prima lettura dell'avanzamento sul server AIOStreams
- R0-001, R0-002, R0-004: lavoro della generazione

## Developer decides

- Un titolo che è in "Continua a guardare" ma non è mai stato avviato con StreamFast su questo PC non ha una versione ricordata. Con l'avvio automatico spento, aprire l'elenco o far partire la prima versione? Consiglio: aprire l'elenco, come oggi. Succede solo la prima volta per quel titolo e rispetta l'impostazione. Il piano è scritto così.

## Triage

- P2.1-1: T6 -- le quattro prove della 2.1 si fanno insieme a quelle di questa fase, con un exe nuovo che contiene anche la 2.1

## Tasks

- T1 | done | title: Schermata di avvio: passare dal clic in Continua a guardare al video senza mostrare l'elenco | coder: opencode-go/deepseek | files: src/start_screen.rs, src/lib.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.2-001, R0-004, phase-ends/phase-1.2/tasks/T5.md | done-when: dopo il clic nessun fotogramma mostra la finestra delle versioni finché c'è una versione da far partire; al suo posto, dal primo fotogramma, c'è una schermata con immagine del titolo, nome, indicatore e "Annulla", che resta fino al primo fotogramma del video; "Annulla" ed Esc tornano alla Home e un elenco che arriva dopo non fa partire nulla; versione ricordata sparita, elenco vuoto o ricerca fallita aprono l'elenco sulla Home, con il messaggio d'errore quando c'è; la schermata non resta mai bloccata, nemmeno senza client o dopo una riconnessione; un test per ogni caso e `cargo test` verde
  note: comportamento descritto per intero e provabile con elenchi finti (C0002): adatto a DeepSeek.
  Disegno in `src/start_screen.rs`, stato in `src/ui.rs`. Spazio, frecce, F e M non devono arrivare al player prima che un video sia aperto.
  Test da adattare perché oggi vogliono la finestra visibile durante l'attesa: `test_resume_card_while_list_loads_follows_start_rules`, `test_closed_versions_window_cancels_resume_start_when_list_arrives` (diventa il test di "Annulla"), `test_late_resume_list_keeps_window_on_another_title`, `test_resume_list_error_clears_pending_start_and_keeps_window_open`.
  "Riproduci" sul titolo in evidenza e la scheda non cambiano: `test_hero_play_ignores_remembered_version_in_both_list_paths` deve restare com'è, anche se R2.2-001 lo segna da cambiare.
  Se il video non si apre, resta il messaggio nel player con il pulsante per scegliere un'altra versione, come oggi. Lo stile definitivo arriva nelle fasi 2.4 e 2.5: qui basta sobrio e leggibile.
- T2 | done | title: Punto sul disco: salvare la posizione ogni 5 secondi durante la visione, separata per profilo | coder: opencode-go/deepseek | deps: T1 | files: src/watch_positions.rs, src/lib.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.2-003, phase-ends/phase-1.4/tasks/T5.md | done-when: durante la visione `watch_positions.json` viene aggiornato al massimo ogni 5 secondi, e subito quando si mette in pausa; contiene solo profilo, id del titolo, posizione, durata e ultimo punto noto al server, mai un indirizzo; la scrittura avviene fuori dal thread dell'interfaccia e sostituisce il file in un colpo solo, quindi un'interruzione lascia leggibile quello vecchio; un file rovinato non blocca l'app; il punto non torna mai indietro perché lo spostamento iniziale non è ancora arrivato, neanche chiudendo in quel momento; chiusura confermata dal server, fine del video, "rimuovi" e "già visto" tolgono la voce, Disconnetti cancella il file; se l'invio alla chiusura fallisce la voce resta; `cargo test` verde
  note: due brief per DeepSeek: prima `src/watch_positions.rs` con i suoi test, poi l'uso in `src/ui.rs`.
  Trappola principale: dopo la ripresa il `seek` è asincrono e per qualche istante mpv riporta ancora l'inizio del video. Salvare lì cancellerebbe il punto buono. Aspettare che la posizione sia vicina a quella richiesta, oppure che l'utente si sposti da solo.
  Scrivere un file provvisorio nella stessa cartella e rinominarlo. Un solo scrittore alla volta: un salvataggio vecchio non deve finire dopo uno nuovo né dopo la cancellazione della voce. In uscita la voce si toglie prima del segnale su `stop_reports`, altrimenti il processo termina prima.
  Cartella iniettabile come `catalogs_dir`: i test non toccano mai la cartella vera. Con un indirizzo Stremio non si scrive nulla.
- T3 | done | title: Punto sul server: inviare la posizione ogni 10 secondi mentre il video va | coder: opencode-go/deepseek | deps: T2 | files: src/aiostreams.rs, src/ui.rs, tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.2-003, R2.2-004, R1.4-003 | done-when: durante la visione il server finto riceve prima `/Sessions/Playing` e poi `/Sessions/Playing/Progress` al massimo ogni 10 secondi, più uno alla pausa e uno alla ripresa; mai due invii aperti insieme e nessun avanzamento inviato dopo `Stopped`; un server lento o spento non ferma il video, non mostra errori e non accumula richieste; ogni conferma aggiorna nel file locale l'ultimo punto noto al server; un video aperto per pochi secondi non manda nulla di periodico; con un indirizzo Stremio nessuna richiesta; errori senza indirizzo, uuid o password; `cargo test` verde
  note: copia la forma di `report_playback_stopped`, con un server finto che dice subito che cosa è arrivato: adatto a DeepSeek.
  Corpo: `ItemId`, `PositionTicks`, `RunTimeTicks` se nota, `IsPaused`. Una funzione comune per le tre chiamate evita tre copie.
  Vale la stessa protezione di T2 sullo spostamento iniziale. `MockJfPlaybackServer` va esteso: oggi risponde 404 alle due rotte nuove. I tempi si provano passando l'orario alla logica, non aspettando davvero.
- T4 | done | title: Recupero alla riapertura: ripartire dal punto salvato dopo un crash o una chiusura forzata | coder: opencode-go/deepseek | deps: T3 | files: src/watch_positions.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.2-003, R2.2-004 | done-when: un'app che sparisce senza `on_exit` e una seconda sulla stessa cartella e sullo stesso server finto: il titolo è in Continua a guardare e il video riparte al massimo 5 secondi prima dell'ultimo punto visto, anche se il server non aveva ricevuto nulla; il punto recuperato viene inviato al server e la voce tolta solo dopo la conferma; se l'invio fallisce l'app riparte comunque dal punto locale e riprova alla connessione successiva; se il server ha un punto diverso da quello che l'app conosceva, vince il server; un profilo non recupera né invia mai i punti di un altro; `cargo test` verde
  note: la regola "vince il locale o il server" è una funzione pura con pochi casi: adatta a DeepSeek.
  Regola: il locale vale se il punto del server è ancora quello annotato (scarto di 5 secondi, oppure assente in entrambi); altrimenti la voce si scarta. Nel thread di `load_continue_watching`: leggere l'elenco, confrontare, inviare `Stopped` con il punto locale, rileggere l'elenco. Con nessuna voce in sospeso resta una richiesta sola, come oggi.
  Non recuperare la voce del video in corso: l'elenco si ricarica anche mentre l'app è aperta.
- T5 | done | title: Aggiornamento verificato: installare il file scaricato solo se coincide con l'impronta di GitHub | coder: opencode-go/deepseek | files: Cargo.toml, Cargo.lock, src/updater.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.2-002, R2.2-004 | done-when: l'app legge `digest` del file giusto della release e confronta lo SHA-256 di ciò che ha scaricato prima di scrivere qualsiasi cosa sul disco, su Windows, Linux e macOS; impronta diversa, mancante, nulla o in un formato sconosciuto non installano nulla e danno un messaggio in italiano che dice di riprovare o scaricare dalla pagina delle release; maiuscole e minuscole non contano; test con un server locale per file giusto, file alterato e impronta mancante, senza mai sostituire l'exe dei test; in `Cargo.lock` cambia solo l'elenco delle dipendenze di `streamfast`; una lettura reale della nostra ultima release conferma nel riassunto la forma del campo; `cargo test` verde
  note: modifica chiusa in un file, con un esito esatto da confrontare: adatto a DeepSeek.
  Separare "scarica e verifica" (provabile) da "installa" (che chiude il processo). Rendere passabile l'indirizzo delle API ai test. `sha2 = { version = "0.11", default-features = false }`: nessun pacchetto nuovo da scaricare. Provare la funzione con un'impronta nota.
  La sostituzione dell'exe e i nomi dei file non si toccano (L1). La lettura reale la fa l'expert, senza credenziali e senza scaricare l'exe: è un controllo, non un test. Se il campo manca nella release 1.2.0, scriverlo tra i Findings: il comportamento resta "non installare".
- T6 | done | title: Prova completa: verificare avvio, recupero e aggiornamento e costruire l'app da provare | coder: none | deps: T1, T2, T3, T4, T5 | files: HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: phase-ends/phase-2.1/tasks/T8.md, phase-ends/phase-1.4/tasks/T6.md | done-when: `cargo test` è verde; `target/trial/release/streamfast.exe`, con libmpv incorporata, supera `--smoke-test` in cartelle temporanee; `--mock-demo` parte e resta aperto senza errori; il riassunto riporta il percorso completo dell'exe, i sette punti di prova del Context e che cosa succede al salvataggio con la finestra ridotta a icona; il numero di test in `HOW_WE_WORK.md` è aggiornato
  note: nessun codice da scrivere; un difetto trovato qui diventa un task nuovo per DeepSeek, non una correzione al volo. Nessuna ricerca copre questo task: la ricetta è nei riassunti citati.
  Build: copiare la `libmpv-2-1.2.0.dll` della cartella dati locale in `assets/libmpv-2.dll`, poi `cargo build --release --target-dir target/trial` con `tools/run.sh`. L'exe dice ancora 1.2.0: solo il percorso lo distingue. Se la StreamFast in uso blocca il file, usare un'altra cartella sotto `target/`, mai chiudere l'app dello sviluppatore.
  `--mock-demo` usa un server Stremio finto, quindi non salva alcun punto: il recupero lo provano i test e poi lo sviluppatore. Nessun agente usa le cartelle vere dell'app né apre `config.json`.
- T7 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.2/ | coder: none | deps: T6 | done-when: ciò che serve ancora al progetto da .run/2.2/ è al suo posto nel repo e `assets/libmpv-2.dll` è stata tolta
  note: nessuna ricerca copre questo task. Non cancellare `target/trial/`: contiene l'exe da provare alla chiusura.

## Risks

- Il server finto non prova nulla su un'istanza vera: che AIOStreams accetti l'avanzamento e lo restituisca lo dice solo il punto 3 della prova. Il file locale fa comunque funzionare la ripresa su questo PC.
- La versione ricordata si riconosce da un identificativo o dal nome della release. Se l'istanza vera li cambia tra un avvio e l'altro, l'elenco si apre lo stesso: il punto 1 della prova lo mostra, e la causa va cercata lì, non nella schermata.
- `/Sessions/Playing` e le pause possono far partire le notifiche verso servizi esterni collegati ad AIOStreams, per esempio "sta guardando". È il comportamento normale di un client Jellyfin; quali servizi, la ricerca non lo ha trovato.
- La soglia oltre la quale AIOStreams considera un titolo "visto" non è nota. Se un crash avviene vicino alla fine, il titolo può sparire da Continua a guardare: è una regola del server.
- Il salvataggio dipende dai fotogrammi dell'app. Con la finestra ridotta a icona su Windows eframe 0.29.1 sembra continuare ad aggiornarla (letto nel sorgente, non provato): T6 lo controlla. Se si ferma, serve un task nuovo.
- Un salto di corrente può perdere anche il file appena scritto; il server ha comunque il punto di pochi secondi prima.
- Se GitHub smettesse di pubblicare le impronte, l'aggiornamento automatico si fermerebbe con un messaggio e resterebbe quello a mano. Una segnalazione isolata di campo assente esiste (R2.2-004).
- `src/ui.rs` è toccato da quattro task: girano uno alla volta e i numeri di riga valgono per `edb8355`. Dopo T1 cercare per nome.

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-30 router: T2 next -> done
- 2026-12-30 router: T3 next -> done
- 2026-12-30 router: T4 next -> done
- 2026-12-30 router: T5 next -> done
- 2026-12-30 router: T6 next -> done
- 2026-12-30 router: T7 next -> done
