# Phase 2.7 — Etichette sui poster: al massimo una scritta breve per poster, con regole scritte e una casella che le spegne        (implements GENERATION_PLAN.md phase 2.7)
Milestone: i poster mostrano al massimo un'etichetta ("Nuova uscita", "Nuovi episodi", "Dal regista X", "Con X") e la casella "Etichette sui poster" nella sezione Badge delle impostazioni la spegne; lo sviluppatore lo controlla con l'exe di prova sulla propria istanza
Approved: 2026-12-31   Planner: claude-opus-5-6/high   Plan-hash: 5151feda690f4247b76853da7a7818092f36f4ec67008c6b044eb9e1190a32a5

## Context

Situazione letta nel repo il 2026-12-31 (commit `92aabf9`, versione 1.4.0).

**Che cosa c'è oggi**
- Nessuna etichetta. Il campo `poster_labels_enabled` esiste già nella configurazione, acceso di partenza, ma niente lo legge. La casella è nascosta dalla 1.3 perché non aveva effetto.
- Tutti i poster passano da una sola funzione (`draw_poster_card`): Home, Film, Serie, catalogo, ricerca, titoli simili nella scheda. "Continua a guardare" usa schede larghe, non poster: resta senza etichette.
- L'istanza manda già persone (attori e registi) e data di uscita dentro gli elenchi che l'app chiede, quando l'addon del catalogo le ha (R2.7-001). L'app le riceve e butta via registi e data (R2.7-002).
- L'app non sa quali film sono stati visti fino in fondo. L'istanza lo sa, per profilo, dal più recente (R2.7-001).
- La data dell'ultimo episodio uscito non arriva dall'istanza in modo affidabile: serve TMDB.

**Regole delle etichette** (una sola per poster, vince la prima che vale; "oggi" è la data UTC, come nel resto dell'app)
1. **Nuova uscita**: film uscito, o serie al debutto, da 0 a 45 giorni fa.
2. **Nuovi episodi**: solo serie, ultimo episodio uscito da 0 a 14 giorni fa.
3. **Dal regista X**: solo film; il primo regista del film che ha diretto almeno un titolo già guardato dal profilo.
4. **Con X**: il primo, tra i primi tre attori del titolo, presente in almeno due titoli già guardati dal profilo.
- Le regole 3 e 4 non sono ancora confermate: vedi `## Developer decides`. I numeri 45, 14, 3, 2 e 1 sono costanti con un nome, in un posto solo.
- Le regole 3 e 4 non valgono su un titolo già guardato o iniziato: l'etichetta è un suggerimento.
- Una data futura non dà etichetta. Il 1° gennaio vale come "giorno ignoto": AIOStreams trasforma così un anno senza giorno (R2.7-001). Un dato che manca non dà etichetta, mai un'ipotesi.
- Rispetto ad Antigravity cambia l'ordine: una serie al debutto dice "Nuova uscita", non "Nuovi episodi", che per lei sarebbe ovvio.
- La data di un film è quella di uscita data dall'istanza o da TMDB, in genere il cinema: non dice che il film sia già disponibile in buona qualità.

**"Già guardato"** = film visti fino in fondo secondo l'istanza (i 100 più recenti del profilo), più i titoli in "Continua a guardare" e le serie raggiunte, quando l'app ne ha le persone. Le persone di un profilo non si mescolano mai con quelle di un altro.

**Quando si chiede qualcosa a TMDB**
- Solo con la chiave TMDB dell'istanza, etichette accese, poster visibile da circa mezzo secondo, e solo se il dato manca e può servire:
  - serie: ultimo episodio e debutto, tranne le serie che l'istanza dà per finite;
  - film: data, se manca o è un 1° gennaio e l'anno è quello corrente o il precedente; persone, se l'istanza non le dà e il profilo ha già registi o attori guardati.
- Le risposte restano su disco: un giorno per le serie, 30 giorni per i film. Al massimo due richieste insieme, dopo le immagini. Un 429 ferma anche queste (pausa già esistente).
- Senza chiave le etichette che ne hanno bisogno non compaiono, senza avvisi. Con le etichette spente non parte nessuna di queste richieste, nemmeno quella dei titoli guardati.

**Aspetto**: una scritta piccola in alto a sinistra sul poster, su fondo scuro, testo chiaro, leggibile su un'immagine chiara; niente oro, niente rosso (R74, R85), nessun colore nuovo se uno di `theme.rs` basta. Un nome lungo si accorcia coi puntini su una riga. Compare senza spostare nulla. Al passaggio del mouse resta, e il titolo in basso si legge come oggi.

**Da dove si parte** (R59): `C:\Users\97pap\Desktop\StreamFast-antigravity`, `src/labels.rs` e `LABELS_NOTE.md` (I26), già rivisti in R2.7-002. La scelta è una funzione pura con test ai limiti: si tiene. Da cambiare: ordine, soglia degli attori, primi tre attori, lettura della data da testo. Il disegno `draw_poster_label` non si copia: ha misure scritte a mano, e l'app ha già `one_line`. Quella cartella si legge soltanto, e il coder esterno non può leggerla: l'esperto copia `src/labels.rs` in `.run/2.7/`.

**Vincoli**
- L1 e `docs/PRE_PA3_STATE.md`: cambia ciò che si vede, non i meccanismi.
- L2: niente segreti né indirizzo dell'istanza in log, errori, test, immagini, file salvati, commit. Agenti e test mai sull'istanza reale né su TMDB vero: solo server finti. L'app si avvia con `LOCALAPPDATA` e `APPDATA` su una cartella di prova e la vera cartella `StreamFast` nel PATH.
- Colori e misure con un nome in `src/theme.rs`, disegno in `src/widgets/` (C0053). Testi dell'interfaccia in italiano.
- Coder: solo `opencode-go/deepseek` (R1), 2 nuovi tentativi dopo aver corretto il brief, poi `blocked`. Consegne piccole, una modifica per brief. L'aspetto lo decide l'esperto e lo scrive nel brief in numeri e nomi. Le risposte in volo si controllano quando cambiano titolo, profilo o chiave (R134).
- `src/ui.rs` ha 19.094 righe: lettura per intervalli, mai intero.
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash. `cargo test` passa con 1018 test, 918 con `--lib`; chi ne aggiunge aggiorna i numeri in `HOW_WE_WORK.md`.
- Nessuna pubblicazione in questa fase: niente numero di versione, `RELEASE_NOTES.md` o tag. Le cartelle `target/trial*` restano; niente `cargo clean`.
- Fuori: traduzione dei testi (2.8), righe "Perché hai visto" e consigli (Gen 3), etichette su "Continua a guardare".

## Rationale

- Prima le regole senza schermo né rete (T1), poi i dati che arrivano già (T2), poi il disegno con la casella (T3): da T3 l'app mostra "Nuova uscita" e si può spegnere. Le due fonti che costano richieste arrivano dopo, una per volta: titoli guardati (T4), TMDB (T5).
- Una sola funzione decide: poster, test e scena dell'album usano la stessa, e la regola non confermata si cambia lì in una riga.
- La casella sta con il disegno e non in fondo: ogni richiesta aggiunta dopo nasce già spegnibile.
- Le persone si prendono dall'istanza e TMDB copre i buchi: con circa 36 righe di Home, chiedere tutto a TMDB vorrebbe dire centinaia di richieste.
- Soglia di due titoli per gli attori: con 100 film guardati e 5 attori per film, "almeno uno" metterebbe "Con X" su moltissimi poster, il difetto segnalato in I26.
- Una sola sosta, T6: l'aspetto e quante etichette sono troppe li giudica solo lo sviluppatore, e sulla sua istanza.

## Interfaces

Righe al commit `92aabf9`.

**Dati di un titolo** (R2.7-002)
- `src/types.rs:218` `pub struct CatalogItem` (Default, Clone, PartialEq): `id, media_type, name, poster, backdrop, logo, landscape, poster_shape, description, release_info: Option<String>, imdb_rating, imdb_id: Option<String>, tmdb_id: Option<String>, progress_percent, genres, cast: Vec<String>, poster_rgba, resume_position_secs, episode_of`. Letterali: `src/aiostreams.rs:1913` e `:2642`, `src/cache.rs:258`, `src/page_titles.rs:68`, `src/saved_home.rs:286` e `:638`.
- `src/aiostreams.rs:307` `struct JfItem`: `people: Vec<JfPerson>` (`:330`), `premiere_date: Option<String>` (`:342`), `production_year: Option<u32>`; da aggiungere `Status` ("Ended" o "Continuing", solo serie). `:299` `struct JfPerson { name: String, role_type: Option<String> }`, tipi "Actor", "Director", "Writer", "Producer". `cast` si riempie a `:1898-1907`, primi 5.
- `src/cache.rs:208` `pub(crate) struct CachedCatalogItem`, `From` nei due versi a `:231` e `:258`. Campi nuovi con `#[serde(default)]`.
- `PremiereDate` è ISO con l'ora, per esempio `2026-12-01T00:00:00.000Z`: contano i primi 10 caratteri.

**Titoli guardati** (R2.7-001, R2.7-002)
- Richiesta: `/Users/{id}/Items?Filters=IsPlayed&SortBy=DatePlayed&SortOrder=Descending&Recursive=true&IncludeItemTypes=Movie&Limit=100`, con la sessione del profilo. Modello: `src/aiostreams.rs:907` `pub fn fetch_resume_list(&self, profile_id: Option<&str>) -> Result<ResumeList, String>`, che usa `jf_session_for_profile(profile_id)`.
- `resume_items: Vec<CatalogItem>`; `reached: HashMap<String, Reached>` (`src/saved_series.rs:253`, chiave = id della serie); `items_by_id` dà le persone di una serie se è in un catalogo caricato.
- File per profilo: modello `src/saved_home.rs:199` `pub fn save_resume_in(dir: &Path, owner: &str, items: &[CatalogItem], secrets: &[String])` e `:215` `load_resume_in(dir: &Path, owner: &str) -> Vec<CatalogItem>`.
- Cambio profilo e uscita: `connect` in `src/ui.rs` aumenta `generation` (`:1139`) e svuota gli elenchi (`:1165-1220`); `fn clear_saved_home(&mut self)` a `:1532`. Risposte con `gen` e `profile_id`, come `WorkerMsg::ResumeLoaded` (`:2829`).

**TMDB** (R2.7-002, R2.7-001)
- `src/tmdb_search.rs:41` `pub enum Query { SeriesIds { series_id }, Find { series, imdb_id }, Title { series, tmdb_id }, Still { tmdb_id, season, episode } }`; `:49` `enum Answer`; `:63` `enum Outcome { Answer(Answer), Limited(Duration), Rejected }`; `:93` `enum Resolved { Address(String), Nothing, Ask(Query) }`; `:99` `MAX_OPEN_SEARCHES: usize = 4`, oggi tutto delle immagini.
- `TmdbClient::ask(&Query) -> Outcome` (`:312`); `TmdbSearches::{start, finish, finish_stale, new_connection, pause, paused_for}` (`:544-596`).
- Giro completo da copiare: `fn search_missing_pictures(&mut self, ctx: &egui::Context)` (`src/ui.rs:2233`) e `WorkerMsg::TmdbAnswer { gen, read, query, outcome }` (`:3258`).
- Risposte: `/3/tv/{id}`: `first_air_date`, `last_episode_to_air.air_date`; `/3/movie/{id}?append_to_response=credits`: `release_date`, `credits.cast[].{name, order}`, `credits.crew[].{name, job}` (regista = `"Director"`). Date `YYYY-MM-DD`.
- `src/tmdb_titles.rs:76` `pub fn today() -> String`; `:84`, `:90`, `:104` funzioni private sulle date. Non esiste una differenza in giorni.

**Poster e impostazioni** (R2.7-003)
- `src/widgets/cards.rs:16` `pub(super) fn poster_card_impl(ui: &mut egui::Ui, size: Vec2, art: Art<'_>, name: &str) -> Response`; ci passa `poster_card_texture`. I poster senza immagine hanno un disegno a parte: `missing_image_impl`, usato da `missing_image_card` (`:252`) e `missing_image_card_on_window` (`:262`), col nome al centro. L'etichetta va su entrambi; R2.7-003 dice per errore che passa tutto da `poster_card_impl`. Oggi al passaggio del mouse aggiunge una sfumatura nel 55% basso, il nome e un bordo; altrimenti solo l'immagine.
- `src/home_view.rs:434` `pub(crate) fn draw_poster_card(ui: &mut egui::Ui, item: &CatalogItem, images: &mut ImageShelf, view_priority: Priority, near: Rect, size: Vec2, on_window: bool) -> bool`: fuori da `near` non disegna; unico punto comune ai poster con e senza immagine; "visibile" è `rect.intersects(ui.clip_rect())`.
- `src/home_view.rs:528` `draw_catalog_row`, `:590` `draw_poster_grid(ui, items, images, pad, on_window) -> Option<String>`. Chiamate nell'app: `src/ui.rs:4037` (ricerca), `:4210` (righe della Home), `:4300`, `:4378` (Film e Serie), `src/ui/catalog_view.rs:143`, `src/ui/detail_view.rs:912` (titoli simili). Nei test: `src/ui.rs:7762`, `:16296`, `:16326`, `src/ui/tests/catalog_rows.rs`, `src/ui/tests/pages_look.rs:1255`.
- `src/theme.rs:549` `poster_size(screen) -> Vec2`: da 212x318 a 480 di larghezza, 240x360 a 1080p. `src/widgets/paint.rs:126` `pub(super) fn one_line(painter: &egui::Painter, text: &str, font: FontId, color: Color32, max_width: f32) -> Arc<egui::text::Galley>` accorcia coi puntini.
- `src/types.rs:126` `pub poster_labels_enabled: Option<bool>`; nell'app `src/ui.rs:429`, partenza `true` a `:688`, lettura `:722`, salvataggio `:1037`.
- `src/ui/settings_view.rs:321` `fn render_badge_settings(&mut self, ui: &mut egui::Ui) -> bool` (scheda 8); nota `DISABLED: "Etichette sui poster"` a `:676-679`, da togliere.

## Cookbook

- C0031: chiedere a una seconda fonte solo ciò che il server non dà, e la trappola delle chiavi "finite per sempre"
- C0030: tenere un segreto solo in memoria e provarlo
- C0038: immagini col mouse sopra e test dei poster senza nomi disegnati
- C0043: album di tutte le schermate e scene nuove
- C0053: controllo dello stile su tutto `src/`
- C0058: immagini prima e dopo affiancate
- C0060: immagini "prima" dal commit `45ee9d5`
- C0061: misure che seguono la finestra, immagini a 1920x1080 e 2560x1440

## Research

- R2.7-001: che cosa mandano davvero AIOStreams e TMDB (date, persone, titoli guardati)
- R2.7-002: dati che l'app tiene per titolo, coda di TMDB, revisione di `labels.rs`
- R2.7-003: dove si disegnano i poster, casella e configurazione, test
- R2.7-004: che cosa dicono i documenti passati su etichette, TMDB e sezione Badge
- R0-001, R0-002, R0-005: ricerca della generazione 2 su istanza, codice e TMDB
- R2.5-012: date di uscita, limiti e durata della cache di TMDB

## Developer decides

- Quando scrivere "Dal regista X" e "Con X" (proposta mia, mai confermata: R63). Consiglio: il regista se hai già guardato almeno un suo film; l'attore solo se è tra i primi tre nomi e l'hai già visto in almeno due titoli. Con un solo titolo basterebbe un attore qualunque e quasi ogni poster avrebbe una scritta. Le regole 3 e 4 di questo piano sono scritte così.

Fuori dal piano, solo da sapere: la compilazione della 1.4.0 su Linux e macOS si è fermata per due test, quindi è uscito solo il file per Windows.
- Linux, causa probabile trovata leggendo il codice, non riprodotta: quando il server rifiuta l'accesso l'app svuota la Home, ma una risposta dei cataloghi partita prima può arrivare dopo e rimettere i titoli in memoria (`src/ui.rs:2802`: `clear_saved_home` non cambia `generation`). È un piccolo difetto vero dell'app, non solo del test.
- macOS: il test aspetta 20 secondi che la Home si aggiorni e non succede; causa non trovata.
- Consiglio: un piccolo lavoro a parte, prima della prossima release.

## Triage

- I26: T1 -- `labels.rs` di Antigravity è la base delle regole, adattata; il suo disegno non si usa
- I29: T1 -- la regola su registi e attori entra come proposta, da confermare con questo piano; i dati arrivano in T4
- P2.6-1: T6 -- le immagini "prima" vengono dal commit `45ee9d5`, le cartelle `target/trial*` restano

## Tasks

- T1 | done | title: Regole delle etichette: scegliere al massimo una scritta per titolo, con funzione pura e test | coder: opencode-go/deepseek | files: src/poster_labels.rs, src/lib.rs, src/tmdb_titles.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.7-002, R2.7-001 | done-when: una funzione senza egui, rete né orologio riceve dati del titolo, persone guardate e "oggi", e dà nessuna o una etichetta secondo le quattro regole del piano; ci sono test per ogni limite (0, 14, 15, 45 e 46 giorni, domani, 1° gennaio, data rotta o vuota), per l'ordine, per la serie al debutto, per l'attore visto una e due volte, per il quarto attore, per il titolo già guardato e per i nomi con maiuscole e spazi diversi; a schermo non cambia nulla
  note: funzione piccola con casi già elencati: coder esterno. L'esperto copia `src/labels.rs` di Antigravity in `.run/2.7/` per il coder. Le funzioni sulle date di `tmdb_titles.rs` si riusano invece di averne due copie. Se lo sviluppatore ha cambiato la regola di registi e attori all'approvazione, vale la sua.
- T2 | done   | title: Dati dall'istanza: conservare data di uscita, registi e serie finita per ogni titolo | coder: opencode-go/deepseek | deps: T1 | files: src/types.rs, src/aiostreams.rs, src/cache.rs, src/page_titles.rs, src/saved_home.rs, src/mock_jellyfin.rs, tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.7-002, R2.7-001, T1 | done-when: `CatalogItem` conserva data di uscita, registi e "serie finita" da cataloghi, ricerca, ripresa e copia su disco; un file salvato da una versione precedente si legge ancora; un titolo senza questi dati, o con dati di forma strana, non rompe l'elenco; `cast` resta di soli attori, come oggi; il server finto manda registi e date, comprese una data recente e un 1° gennaio; a schermo non cambia nulla
  note: campi e punti già elencati, provati con risposte finte: coder esterno. AIOStreams manda persone e data anche se non sono in `Fields=`; aggiungere `PremiereDate` agli elenchi serve solo a un Jellyfin semplice. Le date finte si calcolano da oggi, o i test scadono.
- T3 | done   | title: Etichetta sul poster: disegnarla in ogni pagina e rimettere la casella che la spegne | coder: opencode-go/deepseek | deps: T2 | files: src/widgets/cards.rs, src/widgets/tests.rs, src/theme.rs, src/home_view.rs, src/ui.rs, src/ui/catalog_view.rs, src/ui/detail_view.rs, src/ui/settings_view.rs, src/ui/screens.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.7-003, T1, T2, phase-ends/phase-2.6/tasks/T6.md, phase-ends/phase-2.6/tasks/T4.md | done-when: "Nuova uscita" compare sui poster giusti in Home, Film, Serie, catalogo, ricerca e titoli simili, mai su "Continua a guardare"; nessun poster ne ha due e un titolo senza etichetta si disegna identico a prima; una scena nuova dell'album mostra le quattro etichette, un nome lungo accorciato, un poster chiaro, uno scuro e uno senza immagine, guardata dall'esperto a 900x560, 1240x760 e 2560x1440 anche col mouse sopra; la casella "Etichette sui poster" è nella sezione Badge, accesa di partenza, agisce subito e resta alla riapertura; chi l'aveva spenta la ritrova spenta; la nota `DISABLED` non c'è più; il tempo di un fotogramma della Home (`speed_home_frame`) non peggiora oltre la variazione tra due misure uguali, con i numeri nel riassunto
  note: l'aspetto lo decide l'esperto in numeri, il coder esterno trascrive, in tre consegne: disegno con la scena, collegamento alle pagine, casella. L'etichetta di un titolo si calcola una volta e si ricorda, non a ogni fotogramma; si ricalcola quando cambiano dati, profilo o giorno. "Scelta iniziale" e "Mostra tutti" riguardano solo i badge delle versioni e non toccano la casella. Nella riga dei primi dieci il numero grande non deve coprire la scritta.
- T4 | done   | title: Registi e attori già visti: leggere i film guardati del profilo e usarli nelle etichette | coder: opencode-go/deepseek | deps: T3 | files: src/aiostreams.rs, src/poster_labels.rs, src/saved_home.rs, src/cache.rs, src/ui.rs, src/mock_jellyfin.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.7-001, R2.7-002, T1, T3, C0030 | done-when: con il server finto "Dal regista X" e "Con X" compaiono secondo le regole e non su titoli già guardati o iniziati; la richiesta dei film guardati parte in sottofondo dopo i primi cataloghi, al massimo una volta al giorno per profilo, e mai con le etichette spente; alla riapertura le persone vengono dal disco; un test cambia profilo mentre la risposta è in volo e nessuna persona passa da un profilo all'altro; uscita e svuotamento della cache cancellano il file, che non contiene segreti né indirizzi; se la richiesta fallisce la Home funziona come oggi, senza avvisi
  note: stesso schema della lista di ripresa, con modello pronto: coder esterno, in due consegne (richiesta e file, poi collegamento). Sul disco bastano id dei titoli guardati e nomi con il conteggio, non la cronologia intera. Un film finito in questa sessione conta subito, se l'app ne ha le persone. L'istanza costruisce ogni titolo della pagina: per questo il limite è 100 e una volta al giorno.
- T5 | done   | title: Dati da TMDB: chiedere episodi recenti, date e persone solo per i poster visibili, con memoria su disco | coder: opencode-go/deepseek | deps: T4 | files: src/tmdb_search.rs, src/poster_labels.rs, src/home_view.rs, src/ui.rs, src/cache.rs, src/mock_jellyfin.rs, src/ui/tests/tmdb_fallback.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.7-001, R2.7-002, R2.5-012, T3, T4, C0031 | done-when: con il server finto "Nuovi episodi" compare sulle serie giuste e i dati mancanti dei film arrivano da TMDB; i test provano che si chiede solo per poster visibili da circa mezzo secondo, solo nei casi elencati nel piano, una volta per titolo, al massimo due richieste insieme e mai prima delle immagini in attesa; nessuna richiesta senza chiave, con chiave rifiutata, durante la pausa di un 429 o con etichette spente; alla riapertura le risposte vengono dal disco finché non scadono (1 giorno serie, 30 film) e una risposta "niente" non si richiede a ogni avvio; una risposta arrivata dopo un cambio di profilo o di chiave non finisce nel posto sbagliato; il file non contiene la chiave; `speed_home_scroll` non peggiora oltre la variazione tra due misure uguali
  note: il lavoro più delicato della fase: coder esterno in tre consegne (domanda e risposta nel client, memoria su disco, collegamento ai poster visibili), ciascuna coi suoi test. `test_4_scrolled_home_asks_tmdb_only_for_banner_and_resume_titles` oggi vieta ogni richiesta per i titoli delle righe: deve continuare a vietarla per le immagini, e per le etichette ammettere solo i poster visibili; non si cancella. Un titolo con solo l'id IMDb passa da `Query::Find`, già esistente. Un errore di rete non si salva come "niente".
- T6 | done   | title: Prova completa ed exe di prova: guardare ogni pagina con le etichette e farla vedere allo sviluppatore | coder: opencode-go/deepseek | deps: T5 | files: src/, README.md, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T3, T4, T5, C0060, phase-ends/phase-2.6/tasks/T7.md | review: yes | done-when: `cargo test` è verde; nell'album cambiano solo le scene con poster e la sezione Badge, e di queste ci sono immagini prima (commit `45ee9d5`) e dopo affiancate in `.run/2.7/confronto/`, guardate dall'esperto; con la casella spenta le scene con poster sono identiche a prima; `target/trial-2.7/release/streamfast.exe` passa `--smoke-test` con cartelle di appoggio vuote e gli exe precedenti sono intatti; il riassunto ha al massimo cinque prove brevi per la sua istanza; lo sviluppatore ha visto le etichette e ha risposto
  note: il coder serve solo per correggere ciò che stona. Unica sosta della fase. Le prove: Home con le etichette, una serie che segue con un episodio recente, un "Dal regista" o "Con" che riconosce, casella spenta e riaccesa, riapertura. Gli si chiede in una riga se sono troppe, poche o giuste: le soglie sono costanti e si cambiano qui. Se di registi e attori non ne vede quasi nessuno, l'istanza forse non manda le persone e serve la chiave TMDB: glielo si dice prima.
- T8 | done | pa-expert | coder: opencode-go/deepseek | title: Scelta delle lingue nei badge: in Impostazioni, Badge, quali lingue audio e quali sottotitoli mostrare | files: src/version_badges.rs, src/ui.rs, src/ui/, src/config.rs, src/widgets/ | done-when: in Impostazioni, Badge, si scelgono separatamente le lingue audio e le lingue dei sottotitoli da mostrare, con un modo rapido per selezionarle tutte o nessuna, di partenza tutte come oggi, la scelta resta dopo il riavvio, le versioni mostrano solo le lingue scelte e il contatore in più non conta quelle escluse, il filtro delle versioni trova ancora anche le lingue nascoste, le config esistenti si leggono senza perdite, cargo test verde, nuovo exe di prova in target/trial-2.7b/ senza toccare i precedenti | verify: cargo test | reads: — | deps: T6 | est-ctx: — | review: no | wait-for: —
- T7 | done   | title: Phase cleanup: move what the repo still needs out of .run/2.7/ | coder: none | deps: T6 | done-when: ciò che serve ancora da `.run/2.7/` è al suo posto nel repo; nessuna immagine delle schermate è seguita da git; le regole delle etichette approvate sono scritte in testa a `src/poster_labels.rs`; le tecniche nuove sono nel cookbook e C0060 dice come rifare le immagini approvate della 2.7; le cartelle `target/trial*` sono intatte
- T9 | done | pa-expert | coder: opencode-go/deepseek | title: Scelta semplice di audio e sottotitoli nel player: una voce per lingua, la traccia migliore, forzati distinti dai completi | files: src/player/, src/ui.rs, src/ui/, src/widgets/ | done-when: il menu audio mostra una voce per lingua con il solo nome italiano della lingua, scegliendo la traccia migliore (più canali, poi codec migliore) senza preferire le tracce di commento, il menu sottotitoli mostra per ogni lingua i completi e a parte i forzati (gli SDH contano come completi), nessun nome di codec o titolo tecnico a schermo, le tracce senza lingua si vedono come Lingua sconosciuta e restano tutte raggiungibili, la traccia già attiva risulta selezionata e la lingua preferita si applica come prima, test che provano questi casi, cargo test verde, nuovo exe di prova in target/trial-2.7c/ senza toccare i precedenti | verify: cargo test | reads: — | deps: T7 | est-ctx: — | review: no | wait-for: —
- T10 | done | pa-expert | coder: opencode-go/deepseek | title: Etichette Vincitore Oscar e Candidato Oscar sui poster | files: src/poster_labels.rs, src/home_view.rs, src/ui.rs, src/cache.rs, assets/ | done-when: i poster mostrano Vincitore Oscar o Candidato Oscar, dal campo awards dei cataloghi quando l'istanza lo manda (Won N Oscar, Nominated for N Oscar, mai altri premi scambiati per Oscar), altrimenti da un elenco per id IMDb incluso nell'app e generato da Wikidata con uno script ripetibile, completezza dell'elenco controllata su un campione di vincitori e candidati noti e riportata, nessuna chiave nuova e nessuna richiesta a Wikidata mentre l'app gira, resta al massimo una etichetta per poster con ordine Nuova uscita, Nuovi episodi, Vincitore Oscar, Candidato Oscar, Dal regista, Con, la casella le spegne tutte, cargo test verde | verify: cargo test | reads: R2.7-005 | deps: T9 | est-ctx: — | review: no | wait-for: —
- T11 | done   | pa-expert | coder: opencode-go/deepseek | title: Etichette in stile Netflix (Nuova stagione, Miniserie, Di tendenza) e un'icona disegnata su ogni etichetta | files: src/poster_labels.rs, src/tmdb_search.rs, src/home_view.rs, src/ui.rs, src/cache.rs, src/widgets/, src/theme.rs | done-when: compaiono Nuova stagione (stagione iniziata da poco in una serie con stagioni precedenti), Miniserie e Di tendenza (classifica settimanale TMDB) solo quando il dato è certo, senza chiave TMDB mancano senza errori, al massimo una etichetta per poster con ordine Nuova uscita, Nuova stagione, Nuovi episodi, Vincitore Oscar, Candidato Oscar, Di tendenza, Dal regista, Con, Miniserie, ogni etichetta vecchia e nuova ha una sua icona a colori disegnata dall'app (non un carattere emoji) leggibile alla misura minima del poster, poche richieste come oggi, cargo test verde, immagini di tutte le etichette guardate dall'esperto, nuovo exe di prova in target/trial-2.7d/ senza toccare i precedenti, al massimo cinque prove brevi per la sua istanza | verify: cargo test | reads: — | deps: T9 | est-ctx: — | review: no | wait-for: —

## Risks

- Nessuno ha provato che cosa mandano i cataloghi della sua istanza: persone e date dipendono dall'addon e potrebbero mancare quasi sempre. TMDB copre i poster visibili, ma i film guardati senza persone non danno registi né attori. Si vede solo a T6.
- La richiesta dei film guardati è stata letta nel codice pubblico di AIOStreams (ramo principale e v2.39.4), non provata. Se l'istanza risponde con un errore restano ripresa e serie raggiunte: meno etichette, nessun danno.
- Che TMDB accetti `credits` come parte aggiunta e chiami il regista "Director" è noto ma non verificato su una risposta letta (R2.7-001); il server finto non lo prova. Un campo assente non deve dare errore.
- Molte serie dei cataloghi popolari hanno un episodio recente: "Nuovi episodi" può comparire spesso in quelle righe. La soglia di 14 giorni è una costante; si decide a T6.
- Richieste in più a TMDB nello stesso limite delle immagini: per questo due alla volta, dopo le immagini, con la stessa pausa.
- La firma di `draw_poster_card` cambia in molti punti, test compresi: T3 lo fa in una consegna sola, senza altri cambiamenti.
- Confronto dei nomi per testo: due persone omonime si confondono, e un nome scritto in modo diverso tra istanza e TMDB non si riconosce. Accettato.
- `test_mpv_ended_replay_and_edge_regressions` è fallito qualche volta senza causa nota (R123): se ricapita da solo si ripete la prova e si annota, non si corregge qui.

## Changes
- 2026-12-31 router: T1 next -> done
- 2026-12-31 router: T2 next -> done
- 2026-12-31 router: T3 next -> done
- 2026-12-31 router: T4 next -> done
- 2026-12-31 router: T5 next -> done
- 2027-01-01 planner: added T8 — Scelta delle lingue nei badge: in Impostazioni, Badge, quali lingue audio e quali sottotitoli mostrare
- 2027-01-01 router: T6 next -> done — Etichette approvate dallo sviluppatore
- 2027-01-01 router: T8 next -> done
- 2027-01-01 planner: added T9 — Scelta semplice di audio e sottotitoli nel player: una voce per lingua, la traccia migliore, forzati distinti dai completi
- 2027-01-01 planner: added T10 — Etichette Vincitore Oscar e Candidato Oscar sui poster
- 2027-01-01 planner: added T11 — Etichette in stile Netflix (Nuova stagione, Miniserie, Di tendenza) e un'icona disegnata su ogni etichetta
- 2027-01-01 router: T7 next -> done
- 2027-01-01 router: T9 next -> done
- 2027-01-01 router: T10 next -> done
- 2027-01-01 router: T11 next -> done
