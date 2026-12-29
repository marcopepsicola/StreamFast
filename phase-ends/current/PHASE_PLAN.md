# Phase 1.2 — Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla        (implements GENERATION_PLAN.md phase 1.2)
Milestone: scelgo una versione, chiudo e riapro l'app, e lo stesso film o episodio riparte da Continua a guardare con quella versione; se non esiste più, si apre l'elenco delle versioni. Si prova con l'app vera: `& "$HOME\.cargo\bin\cargo.exe" run`
Approved: 2026-12-29   Planner: claude-opus-5-6/high   Plan-hash: 07d3d195b780b5d3ad668d0e88b2626788bd84e96118fa96913a63dd29ebc873

## Context

Situazione letta nel codice il 2026-12-29:

- La memoria dell'ultima versione esiste solo a metà: `load_last_versions`, `save_last_versions` e `pick_last_or_first` non hanno chiamate né test (R0-003). Il formato attuale non distingue i profili.
- Il server vero passa dalla strada Jellyfin (`jf_fetch_streams`). Lì ogni versione può avere due identificativi: `version_id` e `release`. Sulla strada Stremio, usata dal server di `--mock-demo`, restano sempre vuoti (R1.2-003).
- Nel codice pubblico di AIOStreams `aiostreams.id` è un hash calcolato da titolo, addon, servizio e file, senza orari né valori casuali; `release` è un hash separato (R1.2-001, R1.2-002). Dentro `id` entra anche un `uuid` di cui non si è trovata l'origine: che resti uguale tra un avvio e l'altro è probabile, non provato.
- Una scheda di Continua a guardare e il pulsante "Riproduci" del film in evidenza passano oggi dallo stesso punto (`play_item`, `src/ui.rs:3074`): il codice non sa da quale dei due arriva il clic. Per una serie la scheda porta l'id dell'episodio.
- `status_text` non viene mostrato all'utente (scope della fase 1.3): non basta per dire "sto caricando".
- Comportamento deciso dallo sviluppatore: da Continua a guardare si parte subito con l'ultima versione usata; altrove l'elenco si apre con l'ultima versione evidenziata; l'opzione di avvio automatico usa l'ultima versione al posto della prima.
- Vincoli ereditati: decisioni di `docs/PRE_PA3_STATE.md`, "Decided, not to be undone"; nessuna nuova dipendenza; nessun refactor; `src/ui.rs` non si divide; testi dell'app in italiano, commenti in inglese; push solo dello sviluppatore.
- Coder: solo `opencode-go/deepseek`, mai il coder Claude. Se fallisce: trovare la causa, correggere il brief, ritentare DeepSeek (2 volte); poi `blocked`.
- `cargo` negli script degli agenti è `"$HOME/.cargo/bin/cargo.exe"`. Partenza: `cargo test` verde con 50 test.

## Rationale

Regola unica, uguale per elenco già in memoria e per elenco appena arrivato dal server:

- versione ricordata e ancora presente: parte da Continua a guardare o con l'avvio automatico; altrimenti si apre l'elenco con quella evidenziata
- versione ricordata ma sparita: si apre l'elenco, anche con l'avvio automatico
- niente di ricordato: come oggi, cioè la prima versione con l'avvio automatico, altrimenti l'elenco

Scelte:

- Si salvano `version_id` e `release` insieme. Si cerca prima il primo, poi il secondo: se l'id cambia, lo stesso file si ritrova con `release`. Se mancano entrambi non si salva nulla. Mai URL, titolo o nome.
- `pick_last_or_first` si sostituisce: se la versione è sparita restituisce la prima, mentre il milestone vuole l'elenco.
- Si salva quando il player accetta l'apertura, in `open_and_play`, l'unico punto da cui passa ogni avvio. Vale anche per l'avvio automatico: è comunque l'ultima versione usata.
- La chiave è l'id del titolo a cui appartiene l'elenco, non `selected_item_id`: chiudere l'elenco di un episodio azzera `selected_episode_id` (`:4288`) e la scelta finirebbe sotto la serie.
- Si scrive su disco solo in `AppMode::Normal`, come `save_preferences`: demo e test non toccano i dati dello sviluppatore.
- "Disconnetti" cancella anche questa memoria, come già fa con profili e cataloghi. "Svuota cache" non la tocca.
- Mentre carica da Continua a guardare si mostra la finestra delle versioni con la rotellina che c'è già, poi parte il video. Se l'utente la chiude prima, il video non parte.
- I dati AIOStreams vanno nel server Jellyfin finto di `tests/jellyfin_metadata_test.rs`, non in quello di `--mock-demo`: il secondo parla solo Stremio e dargli le rotte Jellyfin sarebbe molto più lavoro. Per questo il milestone si prova con l'app vera.
- Ordine: prima gli identificativi, poi il file, poi il salvataggio, poi il riuso. Ogni passo ha i suoi test.

## Interfaces

Esistenti (righe lette al commit `b3b2611`):
- `src/types.rs:133-153 struct StreamVersion { name, title, url: String, .., version_id: Option<String>, release: Option<String> }`
- `src/aiostreams.rs:256 struct JfAioMeta { id: Option<String>, release: Option<String>, resolution, encode, visual_tags, audio_tags, audio_channels, .. }`, campo JSON `aiostreams` di `JfMediaSource` (`:236-253`)
- `src/aiostreams.rs:1251 fn jf_fetch_streams(&self, item_id: &str) -> Result<Vec<StreamVersion>, String>`; `:1299-1300` riempie `version_id` e `release`, scartando le stringhe vuote
- `src/aiostreams.rs:673 pub fn fetch_streams(&self, media_type: &str, item_id: &str) -> Result<Vec<StreamVersion>, String>`
- `src/cache.rs:287 pub fn load_last_versions() -> HashMap<String, String>` · `:297 pub fn save_last_versions(map: &HashMap<String, String>)`, file `last_versions.json` in `cache_dir()`
- `src/cache.rs:85 pub fn save_profiles_in(dir: &Path, ..)` e `:110 pub fn load_profiles_in(dir: &Path) -> Vec<Profile>`: modello con cartella passata come argomento, usato dai test; `:316 fn temp_dir(name: &str) -> PathBuf` nei test
- `src/ui.rs:1084 fn load_streams(&mut self, media_type: &str, item_id: &str, label: &str, year: &str, ctx: &egui::Context)`; chiamate a `:1583 :3080 :3915 :3926 :4278 :4282`
- `src/ui.rs:1148 fn open_and_play(&mut self, stream: &StreamVersion, idx: Option<usize>)`; chiamate a `:1102 :1467 :1598 :4292`
- `src/ui.rs:1448-1487` arrivo di `WorkerMsg::StreamsLoaded { gen, item_id, res }`; `:1056 fn prefetch_streams` manda lo stesso messaggio
- `src/ui.rs:5545 fn pick_last_or_first(streams: &[StreamVersion], key: Option<&str>) -> Option<(usize, StreamVersion)>`
- `src/ui.rs:3930 fn render_versions_modal`; riga attiva `:4084` e `:4100-4115` (`BG_CARD_HOVER`, bordo bianco); chiusura `:4286-4290`
- `src/ui.rs:2955-2970` riga "resume_row"; `:2926` film in evidenza; `:3074-3081` `play_item`
- `src/ui.rs:214 active_profile_id: Option<String>` · `:235 resume_items` · `:262 streams_cache: HashMap<String, Vec<StreamVersion>>` · `:264 pending_auto_play_item_id: Option<String>`
- `src/ui.rs:1982` e `:2356` i due "Disconnetti" · `:604 fn save_preferences(&self)`, modello del controllo `AppMode::Normal`
- Test dell'interfaccia senza finestra: `make_test_app` (`:6395`, `AppMode::MockDemo`, con `tx`/`rx`), `run_frame` (`:6551`), `run_settled_frame` (`:6568`), `sample_stream` (`:6579`), clic simulato in `:6962-7030`
- `tests/jellyfin_metadata_test.rs:133 fn handle_jf_conn`, risposta PlaybackInfo a `:228`, test a `:294`

Nuovi (nomi indicativi):
- `src/types.rs`: `struct LastVersion { version_id: Option<String>, release: Option<String> }`, serde
- `src/cache.rs`: `type LastVersions = BTreeMap<String, BTreeMap<String, LastVersion>>`, cioè profilo, poi id del titolo; `load_last_versions_in(dir)`, `save_last_versions_in(dir, map)`, le due senza `_in` che le chiamano, `clear_last_versions()`
- `src/ui.rs`: campi `last_versions: LastVersions`, `versions_item_id: Option<String>` (il titolo a cui appartiene `self.streams`), `resume_start_item_id: Option<String>`
- `src/ui.rs`: `fn find_last_version(streams: &[StreamVersion], last: &LastVersion) -> Option<usize>` e `fn start_index(streams: &[StreamVersion], last: Option<&LastVersion>, auto_play_first: bool, from_resume: bool) -> Option<usize>`; `None` vuol dire "apri l'elenco"

## Cookbook

- C0001: come simulare libmpv o ffmpeg mancanti; serve solo se un test del player diventa rosso

## Research

- R0-003: i pezzi scollegati e i punti da cui parte la riproduzione
- R1.2-001: da cosa AIOStreams calcola gli identificativi (parafrasi del codice pubblico, non testo esatto)
- R1.2-002: significato di `aiostreams.id` e `aiostreams.release`
- R1.2-003: cosa servono i server finti e come si provano le schermate senza finestra

## Developer decides

- Il pulsante "Aggiorna" nell'elenco delle versioni non riscarica nulla: rilegge l'elenco già in memoria (`src/ui.rs:4274` chiama `load_streams`, che si ferma a `:1096`). Non blocca il milestone, perché alla riapertura dell'app l'elenco si riscarica. Consiglio: correggerlo nella fase 1.3, che si occupa delle opzioni senza effetto.

## Triage

- P1.1-1: drop -- il testo è "niente": il task T5 della fase 1.1 non lasciava lavoro in sospeso

## Tasks

- T1 | done | title: Dati finti: aggiungere gli identificativi AIOStreams al server Jellyfin dei test | coder: opencode-go/deepseek | files: tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --test jellyfin_metadata_test | reads: R1.2-003, R1.2-002 | done-when: un test verde prova che `fetch_streams` legge `version_id` e `release` dal blocco `aiostreams`, uguali in due richieste di fila, e li lascia vuoti quando il blocco manca o contiene stringhe vuote
  note: modifica ripetitiva provata da un comando: adatta a DeepSeek.
  Usare un titolo nuovo nel server finto, senza cambiare `m1` e `m_edge`, già usati da altri test. Valori inventati ma nella forma vera: `id` esadecimale di 32 caratteri che comincia per `a6`, `release` esadecimale di 32 caratteri. Almeno due versioni con la stessa `release` e `id` diversi. Un commento dice che i dati sono inventati sul formato descritto in R1.2-002.
- T2 | done | title: File della memoria: salvare le ultime versioni separate per profilo e titolo | coder: opencode-go/deepseek | deps: T1 | files: src/types.rs, src/cache.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib cache | reads: R0-003 | done-when: i test provano che due profili ricordano versioni diverse per lo stesso titolo, che un file mancante o rovinato dà una memoria vuota senza errori e che la cancellazione funziona
  note: segue il modello `_in(dir)` già presente nello stesso file: adatta a DeepSeek.
  Il vecchio formato non è mai stato scritto da nessuna versione: niente conversione. I test usano solo `temp_dir`, mai `cache_dir()`.
- T3 | done | title: Salvataggio: ricordare la versione ogni volta che parte la riproduzione | coder: opencode-go/deepseek | deps: T2 | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib | reads: R0-003 | done-when: i test provano che avviare una versione la ricorda sotto il profilo attivo e il titolo giusto, che senza identificativi non si ricorda nulla e che nel JSON salvato non compaiono URL né `api_key`
  note: punti di modifica già elencati in Interfaces; la scelta della chiave è decisa qui sopra: adatta a DeepSeek.
  Caricare la memoria all'avvio e scriverla solo in `AppMode::Normal`. Salvare dopo `player.open` riuscito. I due "Disconnetti" svuotano memoria e file.
  `versions_item_id` cambia sempre insieme a `self.streams`. Oggi, con la finestra aperta, `:1455` accetta l'elenco di qualunque titolo: se apro A e subito dopo B, le versioni di A possono comparire sotto B e verrebbero ricordate per B. A finestra aperta si accetta solo l'elenco del titolo mostrato. Un test per questo caso e uno per l'episodio scelto dopo aver chiuso e riaperto l'elenco.
- T4 | done | title: Elenco e avvio automatico: evidenziare e usare l'ultima versione invece della prima | coder: opencode-go/deepseek | deps: T3 | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib | reads: R0-003, R1.2-003 | done-when: i test coprono ogni riga della regola in Rationale per elenco in memoria ed elenco appena arrivato, e l'elenco mostra la scritta "Ultima versione" solo sulla riga giusta, visibile all'apertura anche se è in fondo
  note: logica in due funzioni piccole e provabili più un ritocco grafico: adatta a DeepSeek.
  `find_last_version` e `start_index` sostituiscono `pick_last_or_first`, che si toglie. Confronto: `version_id` esatto su tutta la lista, poi `release` senza distinguere maiuscole.
  Grafica: riusare lo stile della riga attiva più la scritta "Ultima versione"; scorrere fino alla riga una sola volta all'apertura, poi l'utente scorre libero. I test esistenti sull'elenco (`:6836`, `:6962`, `:7309`) restano verdi senza modifiche.
- T5 | done | title: Continua a guardare: far partire subito il video con l'ultima versione usata | coder: opencode-go/deepseek | deps: T4 | files: src/ui.rs, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R0-003, R1.2-001 | done-when: i test provano che dalla scheda il video parte con la versione ricordata, che si apre l'elenco se è sparita o, ad avvio automatico spento, mai scelta, che "Riproduci" sul film in evidenza apre ancora l'elenco e che chiudere la finestra durante il caricamento annulla l'avvio; `cargo test` completo è verde
  note: usa la regola già provata in T4, cambia solo da dove arriva il clic: adatta a DeepSeek.
  Distinguere la scheda dal film in evidenza dove si assegna `play_item` (`:2967` e `:2926`). `resume_start_item_id` si azzera a ogni `load_streams`; all'arrivo dell'elenco il video parte solo se la finestra è ancora aperta su quel titolo.
  Un test ripete il milestone: scelta, salvataggio in una cartella temporanea, app nuova che rilegge la memoria, clic dalla scheda, stessa versione. Aggiornare in HOW_WE_WORK.md i numeri dei test (oggi 50 in tutto, 24 con `--lib`) con quelli contati.
- T6 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/1.2/ | coder: none | deps: T5 | done-when: ciò che serve ancora al progetto da .run/1.2/ è al suo posto nel repo e un'ultima esecuzione di `cargo test` è verde
  Nessuna ricerca copre questo task: è il controllo di chiusura. Non cancellare `target/`.

## Risks

- Gli identificativi del server vero potrebbero cambiare tra un avvio e l'altro, o mancare: nessun test qui lo può provare. Si vede al milestone: l'elenco si apre invece di partire. Primo controllo: se in `%LOCALAPPDATA%\StreamFast\cache\last_versions.json` c'è la voce del titolo e se il suo `release` è ancora tra le versioni. Se manca il blocco `aiostreams`, la riserva è l'`Id` di MediaSource, che nel codice pubblico ha lo stesso valore.
- L'id di un episodio in Continua a guardare potrebbe essere diverso da quello nella pagina della serie (non confermato, R1.2-001). In quel caso una versione scelta dalla pagina non vale per la scheda: la prima volta si apre l'elenco, dalla seconda funziona. Al milestone provare un film e un episodio.
- Due versioni possono avere la stessa `release`: se l'`id` è sparito si prende la prima delle due, che è lo stesso file da un'altra fonte.
- Un link ricordato in memoria può scadere se l'app resta aperta a lungo: il video dà errore e "Aggiorna" oggi non aiuta (vedi Developer decides). Riaprire l'app risolve.
- Le righe di `src/ui.rs` si spostano dopo ogni task: cercare per nome di funzione, non per numero.
- I due avvisi del compilatore a `src/ui.rs:2020` e `:2129` restano per la fase 1.3: non sono errori di questa fase.

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-29 router: T2 next -> done
- 2026-12-29 router: T3 next -> done
- 2026-12-29 router: T4 next -> done
- 2026-12-29 router: T5 next -> done
- 2026-12-29 router: T6 next -> done
