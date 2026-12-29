# Phase 2.1 — Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, senza Live TV        (implements GENERATION_PLAN.md phase 2.1)
Milestone: scorrendo la Home compaiono tutti i cataloghi attivi in AIOStreams, senza Live TV, e l'app resta fluida mentre si caricano; lo sviluppatore lo controlla sulla propria istanza con i quattro punti del Context
Approved: 2026-12-29   Planner: claude-sonnet-5-6/medium   Plan-hash: 9122b3add3306e455b95bb7eea86bb2cc4b8c33a63dfc2a3b6fe7c805b9094db

## Context

Situazione letta nel repo il 2026-12-29 (commit `28882dd`):

- Lo sviluppatore: "nella home vedo dei cataloghi ma non tutti". Vede i primi 6 su circa 36, fino a "Azione e Adrenalina". La causa è `.take(6)` in `src/ui.rs:801`: gli altri non vengono mai chiesti. Elenco dei suoi cataloghi: `docs/feedback-gen2/cataloghi-1.png`, `cataloghi-2.png`.
- Togliere solo il limite farebbe partire circa 36 richieste insieme (un thread per catalogo, `:813-826`) e fino a 60 poster per catalogo. Un poster occupa circa 0,5 MB in memoria (300x450x4, calcolato): 36 x 60 = 2.160 poster, circa 1,1 GB. Oggi nessun poster viene mai tolto dalla memoria. Per questo la fase carica cataloghi e poster solo quando servono.
- Ogni catalogo arrivato riscrive tutto `catalogs.json` sul thread dell'interfaccia (`src/ui.rs:1502-1505`). Con 36 cataloghi sarebbero 36 scritture sempre più grandi.
- Film e Serie non chiedono nulla: rimescolano le righe già caricate dalla Home (`:3287-3303`).
- "lascia stare la live tv per ora": la Live TV resta fuori. Oggi il client trasforma ogni tipo sconosciuto, `livetv` compreso, in `movie` (`src/aiostreams.rs:1130-1133`).
- "I titoli simili escono leggermente dal riquadro": causa trovata. `ScrollArea` di egui 0.29.1 disegna 3 px oltre il proprio bordo (`clip_rect_margin: 3.0`, `style.rs:1321`; `scroll_area.rs:595-600`). Corrisponde a `docs/feedback-gen2/scheda-film.webp`.
- "centra la scritta filtra versioni": causa trovata. `TextEdit::singleline` allinea in alto (`Align2::LEFT_TOP`, `builder.rs:141`) e il campo è alto 34 px (`src/ui.rs:4406-4412`).
- Vincoli ereditati: L1 (scrim sotto la finestra, player e aggiornamento intatti), L2 (nessun segreto in log, errori, cache, test, commit; test e agenti mai sull'istanza reale), nessuna libreria nuova, codice nuovo in file nuovi, nessuna attesa sul thread dell'interfaccia, testi in italiano.
- Coder: solo `opencode-go/deepseek` (R1). Se fallisce: trovare la causa, correggere il brief, ritentare 2 volte; poi `blocked`.
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash.
- Nessuna release in questa fase: la versione intermedia esce dopo la 2.3 e il numero resta 1.2.0.

### Prova dello sviluppatore (Claude la presenta alla domanda di chiusura, con il percorso dell'exe di T8)

1. Scorri la Home fino in fondo: ci sono tutti i cataloghi attivi, nell'ordine del pannello, fino a "Capolavori degli Anni 2000", e "Easy TV" non c'è. Lo scorrimento resta fluido.
2. "Film", "Serie TV" e i due "More Like This", che nel pannello non hanno l'icona della casa: compaiono o no? Va bene in entrambi i casi, serve saperlo.
3. Apri le pagine Film e Serie e scorri: i titoli continuano ad arrivare fino in fondo.
4. Apri un film: i titoli simili restano dentro il riquadro. Apri l'elenco delle versioni: "Filtra versioni..." è centrato in altezza.

## Rationale

- Ordine: prima riconoscere i cataloghi giusti (T1), poi un server finto che li imita (T2), poi le righe (T3) e i poster (T4). Se il limite cadesse prima di T1, in Home comparirebbe la Live TV come film.
- Una riga si carica quando sta per comparire, non tutte in coda all'avvio: chi guarda solo le prime righe non fa 36 richieste. Le prime 4 partono appena arriva l'elenco, così la Home è pronta quando si sceglie il profilo, come oggi.
- Al massimo 4 richieste di catalogo insieme: è lo stesso numero che AIOStreams usa per le proprie ricerche (R2.1-009). Limiti di frequenza del server: non trovati, quindi si resta prudenti.
- Le righe non ancora arrivate occupano già la loro altezza (titolo e riquadri vuoti): senza, tutte sembrerebbero "in vista" insieme e la pagina salterebbe mentre si scorre.
- Un solo tipo di coda con tetto (`src/load_queue.rs`) serve ai cataloghi e ai poster, e in 2.3 a loghi e immagini orizzontali.
- `Manifest.catalogs` contiene solo cataloghi che si possono elencare. Quelli solo per la ricerca vanno in un elenco separato: così Home, Film, Serie e impostazioni non devono filtrare ognuna per conto proprio.
- La ricerca su un'istanza Jellyfin, quella dello sviluppatore, è già una richiesta unica a tutto il server (`src/aiostreams.rs:1152`): il limite di 6 riguarda solo gli indirizzi Stremio. T6 lo toglie ed è piccolo.
- La fluidità si prova contando le locandine disegnate e le richieste aperte, non con un cronometro: i tempi cambiano da un computer all'altro. Il giudizio finale è dello sviluppatore.
- Nessuna fermata prima della chiusura: i quattro punti si provano una volta sola, alla milestone.

## Interfaces

Letti nel codice al commit `28882dd` (R2.1-007, R2.1-008, più la lettura diretta di queste righe).

Client, `src/aiostreams.rs`:
- `pub fn fetch_manifest(&self) -> Result<Manifest, String>` `:367`: Stremio, `parse_json::<Manifest>` senza filtri; Jellyfin passa a `fn jf_fetch_manifest(&self) -> Result<Manifest, String>` `:1115-1150` (`GET /Users/{id}/Views`; `tvshows|series` diventa `series`, tutto il resto `movie`)
- `struct JfItem` `:194`, `collection_type: Option<String>` `:202`: nessun campo per `aiostreams.genreRequired`
- `pub fn fetch_catalog(&self, media_type: &str, catalog_id: &str) -> Result<Vec<CatalogItem>, String>` `:651`; Jellyfin `jf_fetch_catalog` `:1245` (`ParentId`, `IncludeItemTypes=Movie,Series`, `Limit=60`, nessuna pagina successiva); `media_type` fa da tipo di riserva in `jf_map_item` `:1171`
- `pub fn search(&self, query: &str, catalogs: &[CatalogRef]) -> Result<Vec<CatalogItem>, String>` `:586-649`: `.take(6)` a `:597`, una richiesta dopo l'altra, errore solo se non arriva nessun risultato; Jellyfin `jf_search` `:1152`, `Limit=40`
- `pub fn fetch_image(&self, url: &str) -> Result<ImageRgba, String>` `:917`: prima la cache su disco, mai per `127.0.0.1`
- HTTP: connessione 4 s, risposta 8 s, corpo 8 s (`:322-325`)

Tipi, `src/types.rs`:
- `pub struct CatalogRef { #[serde(rename = "type")] pub media_type: String, pub id: String, pub name: String }` `:44-50`
- `pub struct Manifest { id, name, version: String, description, logo: Option<String>, #[serde(default)] types: Vec<String>, #[serde(default)] catalogs: Vec<CatalogRef> }` `:52-63`; è salvato in `catalogs.json`, quindi un campo nuovo vuole `#[serde(default)]`

Cache, `src/cache.rs`:
- `pub fn save_catalogs(manifest: &Manifest, rows: &HashMap<String, Vec<CatalogItem>>)` `:227`, `save_catalogs_in(dir, ..)` `:186` (scrittura diretta), `load_catalogs()` `:274`

Interfaccia, `src/ui.rs`:
- `fn connect(&mut self, ctx: &egui::Context)` `:718-829`: azzera lo stato, `generation += 1`; thread del manifest `:796`, `CatalogsScheduled { gen, count }` `:807`, `CatalogLoaded { gen, catalog_id, res }` `:819`
- Arrivi: `ManifestLoaded` `:1427`, `CatalogsScheduled` `:1453`, `CatalogLoaded` `:1483-1513` (`load_backdrop` del primo titolo di ogni catalogo, `load_posters` di tutti, salvataggio cache; l'errore vecchio non si cancella quando arriva un successo; `fail_smoke` su errore `:1509`), `PosterLoaded { gen, item_id, image }` `:1534` (inviato solo se l'immagine arriva)
- Stato: `catalog_rows: HashMap<String, Vec<CatalogItem>>`, `catalog_errors`, `pending_catalogs: usize` `:228`, `is_loading: bool` `:227`, `poster_textures`, `posters_requested: HashSet<String>` `:253`; altri punti che toccano `is_loading` e `pending_catalogs`: `:1422`, `:2096`, `:2225`, `:2598`, `:2928`, `:2979`
- `fn load_posters(&mut self, items: &[CatalogItem], ctx: &egui::Context)` `:1074`; `fn spawn_parallel_image_jobs(jobs: Vec<(String, String)>, client: Arc<AioStreamsClient>, tx: Sender<WorkerMsg>, ctx: egui::Context, gen: u64, is_poster: bool)` `:5612` (6 thread per gruppo, gruppi senza tetto; la usano anche le immagini degli episodi)
- `fn filtered_catalogs(&self) -> Vec<CatalogRef>` `:2956`; `fn catalog_error_texts(&self, catalogs: &[CatalogRef]) -> Vec<(String, String)>` `:2972` (un solo messaggio quando nessuno è arrivato e tutti hanno lo stesso errore)
- `fn render_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context)` `:3016`: scorrimento verticale `:3032`; pagine Film e Serie `:3287-3370`; righe della Home `:3372-3409`; immagine grande dal primo catalogo arrivato `:3020-3026`
- `fn draw_catalog_row(ui, row_id: &str, title: &str, items: &[CatalogItem], textures: &HashMap<String, TextureHandle>, offsets: &mut HashMap<String, f32>, show_top10: bool, open_catalog: &mut bool) -> Option<String>` `:5773`; carta alta `POSTER_H + 28`, più titolo e 12 px, poi 30 px fra le righe: altezza costante
- `fn draw_poster_grid(ui, items: &[CatalogItem], textures: &HashMap<String, TextureHandle>) -> Option<String>` `:5953`, `fn draw_poster_card(ui, item, tex: Option<&TextureHandle>, card_w: f32, poster_h: f32) -> bool` `:5985`; le stesse funzioni servono la finestra del catalogo `:3442` e i titoli simili `:4244`
- `fn trigger_search(&mut self, ctx)` `:852`: passa `manifest.catalogs` al client
- Scheda: `render_detail_modal` `:3549`, cornice `:3598-3605`, `ScrollArea` `:3607`; campo del filtro `:4406-4412`

Server finto, `src/mock_server.rs`: solo Stremio; `start()` `:61`, un thread per connessione; elenco con 2 cataloghi `:265-277`; `fn catalog_json(media_type: &str, catalog_id: &str) -> String` `:394` risponde sempre con gli stessi 2 titoli per tipo; nessun ritardo né errore. Il server finto Jellyfin sta nel test `tests/jellyfin_metadata_test.rs:332-359`.

AIOStreams, dal sorgente pubblico (R2.1-009, letto tramite riassunti): Live TV = tipo `tv` o `channel`; `genreRequired` compare quando l'extra `genre` del catalogo è obbligatorio; un catalogo misto arriva senza `CollectionType`; tetto di 500 cataloghi nell'elenco, abbassabile da chi gestisce l'istanza.

Nuovi, nomi proposti (l'expert può rifinirli, non cambiarne il ruolo):
- `src/load_queue.rs`: `LoadQueue<T>` con tetto, senza egui né rete: chiedere una voce una volta sola, prendere la prossima se c'è posto, segnare finita, dimenticare, svuotare. Serve a T3 e T4.
- `Manifest.search_catalogs: Vec<CatalogRef>` con `#[serde(default)]`. Serve a T6.
- `WorkerMsg::PosterFailed { gen, item_id }`: libera il posto quando un'immagine non arriva. Serve a T4.

## Cookbook

- C0007: provare la pagina dei cataloghi e i suoi errori (T1, T3, T5)
- C0003: provare che una riga è visibile in un elenco che scorre (T3, T4, T5)
- C0002: provare un caricamento ancora in corso senza rete (T3)
- C0004: provare quale indirizzo viene chiesto al server (T1, T6)
- C0005: provare che gli errori non mostrano indirizzo, uuid o password (T1, T6)

## Research

- R2.1-007: mappa di `src/ui.rs` per questa fase: cataloghi, righe, Film e Serie, ricerca, scheda, test esistenti
- R2.1-008: client, tipi, cache, server finto e test che li toccano
- R2.1-009: AIOStreams, elenco dei cataloghi, Live TV, `genreRequired`, ricerca; dice anche che cosa non è stato trovato
- R0-001: AIOStreams, Home e Live TV (lavoro della generazione)
- R0-004: prima mappa della Home e della scheda (lavoro della generazione)

## Developer decides

- (none)

## Triage

- (none)

## Tasks

- T1 | done | title: Cataloghi giusti: riconoscere Live TV, cataloghi misti e quelli che si aprono solo con un genere | coder: opencode-go/deepseek | files: src/aiostreams.rs, src/types.rs, tests/jellyfin_metadata_test.rs, tests/aiostreams_mock_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.1-008, R2.1-009, R0-001 | done-when: su Jellyfin `livetv` e `genreRequired` non entrano in `Manifest.catalogs` e un catalogo misto non passa più per film; su Stremio restano fuori i tipi `tv` e `channel` e i cataloghi con un extra obbligatorio, mentre quelli che accettano `search` finiscono in `Manifest.search_catalogs`; l'ordine del server è mantenuto; un `catalogs.json` vecchio si carica ancora; un test per ogni caso e `cargo test` verde
  note: regole precise e provabili con dati piccoli: adatto a DeepSeek.
  Il limite di 6 resta fino a T3. Tipo misto (`CollectionType` assente o `boxsets`): un valore proprio, non `movie` né `series`, così gli errori delle pagine Film e Serie (`src/ui.rs:3324-3330`) lo contano in entrambe; il tipo di riserva dei suoi titoli resta `movie`.
  Per Stremio leggere gli `extra` in un tipo privato del client: `CatalogRef` non cambia forma.
- T2 | done | title: Server finto: 36 cataloghi di tipo diverso, con uno lento e uno che fallisce a richiesta | coder: opencode-go/deepseek | deps: T1 | files: src/mock_server.rs, src/ui.rs, tests/aiostreams_mock_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test && "$HOME/.cargo/bin/cargo.exe" run -- --smoke-test | reads: R2.1-008 | done-when: il server finto elenca circa 36 cataloghi mostrabili fra film e serie, più uno `tv`, uno con genere obbligatorio e uno solo per la ricerca; ognuno risponde con titoli propri e abbastanza numerosi da riempire una riga; un catalogo risponde in ritardo; quello che fallisce c'è in `--mock-demo` e nei test ma non in `--smoke-test`; il server sa dire quante richieste di catalogo ha avuto aperte insieme al massimo; `cargo test` e `--smoke-test` verdi
  note: dati ripetitivi da generare in codice, non da scrivere a mano: adatto a DeepSeek.
  Il catalogo che fallisce resta fuori dallo smoke test perché lì un errore di catalogo chiude l'app con esito negativo (`src/ui.rs:1509`). I due cataloghi attuali restano primi, con gli stessi id: altri test li usano.
  Avvio dell'app dagli agenti: `LOCALAPPDATA` e `APPDATA` su cartelle sotto `.run/2.1/`, la cartella StreamFast vera solo nel PATH per libmpv.
- T3 | done | title: Home completa: caricare ogni riga quando sta per comparire, al massimo quattro alla volta | coder: opencode-go/deepseek | deps: T1, T2 | files: src/load_queue.rs, src/lib.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.1-007, R0-004 | done-when: `.take(6)` non c'è più; all'arrivo dell'elenco partono le prime 4 righe e le altre solo entro circa una schermata dalla vista; mai più di 4 richieste di catalogo aperte, provato con il server finto; scorrendo fino in fondo compaiono tutti i cataloghi nell'ordine del server; una riga in attesa occupa già la sua altezza; un errore resta nella sua riga e sparisce se quel catalogo poi arriva; risposte di una connessione vecchia non contano; `cargo test` verde
  note: la logica della coda si prova da sola, senza finestra: il coder ha un test che dice subito che cosa non va. È il task più delicato: due brief, prima `src/load_queue.rs` con i suoi test, poi l'uso in `src/ui.rs`.
  `CatalogsScheduled` non serve più. `is_loading` diventa vero finché manca l'elenco o c'è una richiesta aperta: controllare tutti i punti elencati in Interfaces e il test della disconnessione (`src/ui.rs:8288-8332`).
  Conservare il messaggio unico quando tutti i cataloghi chiesti falliscono per lo stesso motivo (`:2990`): con il server spento non deve comparire una fila di errori uguali, né una fila di riquadri vuoti senza fine.
  Un catalogo arrivato vuoto non lascia un buco, come oggi. L'immagine grande in alto usa il primo catalogo con titoli: chiedere lo sfondo solo per quel titolo, non per il primo di ogni catalogo (`:1494-1496`).
- T4 | done | title: Poster leggeri: scaricare e disegnare solo quelli in vista e liberare la memoria degli altri | coder: opencode-go/deepseek | deps: T3 | files: src/ui.rs, src/load_queue.rs, src/cache.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.1-007 | done-when: un poster si chiede solo quando la sua carta è in vista o sta per esserlo, in Home, Film, Serie, ricerca, finestra del catalogo, titoli simili e Continua a guardare; al massimo 6 scaricamenti di poster insieme in tutta l'app; in memoria restano al massimo 400 poster e quelli in vista non vengono mai tolti; un poster tolto ricompare tornando indietro; con 36 cataloghi da 60 titoli un fotogramma disegna solo le carte vicine alla vista; `catalogs.json` si scrive fuori dal thread dell'interfaccia, quando la coda è vuota e mai due volte insieme; `cargo test` verde
  note: tre pezzi separati, ognuno con il suo test: adatto a DeepSeek con tre brief (richiesta e tetto; memoria; righe fuori vista e scrittura della cache).
  400 poster sono circa 215 MB, poco più dei 360 che i 6 cataloghi di oggi possono già tenere. Se la vista ne contiene di più, vince la vista.
  Ordine: prima gli ultimi chiesti, così chi scorre veloce vede subito le righe dove si ferma. Un'immagine che non arriva deve liberare il posto (`PosterFailed`) e non essere richiesta a ogni fotogramma.
  Le immagini degli episodi e dei profili restano come sono. Togliere un poster significa toglierlo anche da `posters_requested`.
- T5 | done | title: Pagine Film e Serie: far arrivare i titoli di tutti i cataloghi mentre si scorre | coder: opencode-go/deepseek | deps: T3, T4 | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.1-007 | done-when: aprendo Film o Serie senza passare dalla Home i titoli si caricano; quando la fine della griglia si avvicina partono i cataloghi successivi di quella pagina, misti compresi, fino all'ultimo; i titoli già mostrati non cambiano posto quando ne arrivano altri; in fondo c'è un indicatore solo mentre si carica; il testo "Nessun film disponibile" compare solo quando tutti i cataloghi della pagina hanno risposto; gli errori restano visibili sopra la griglia; `cargo test` verde
  note: riusa la coda di T3, quindi stesso tetto di 4. Adatto a DeepSeek: comportamento descritto per intero e provabile senza rete (C0007).
  Titoli nell'ordine di arrivo dei cataloghi, senza doppioni: l'ordine del server farebbe saltare la griglia quando un catalogo precedente arriva dopo.
- T6 | done | title: Ricerca completa: interrogare tutti i cataloghi che la accettano, quattro alla volta | coder: opencode-go/deepseek | deps: T1, T2 | files: src/aiostreams.rs, src/ui.rs, tests/aiostreams_mock_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.1-008 | done-when: con un indirizzo Stremio la ricerca interroga tutti i `search_catalogs` e nessun altro, al massimo 4 insieme; i risultati sono senza doppioni e sempre nello stesso ordine, quello dei cataloghi; un catalogo che fallisce non nasconde i risultati degli altri; la ricerca Jellyfin resta una richiesta sola; `cargo test` verde
  note: modifica chiusa in una funzione, con il server finto a verificarla: adatto a DeepSeek.
  `std::thread::scope` basta, è già usato per i profili (`src/aiostreams.rs:1100`). Nessuna libreria.
- T7 | done | title: Due ritocchi: tenere i titoli simili nel riquadro e centrare "Filtra versioni..." | coder: opencode-go/deepseek | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.1-007, R0-004 | done-when: nella scheda, scorrendo a metà di una fila di poster, nessun disegno esce dai bordi della finestra, né sotto né sopra; nel campo del filtro il testo d'esempio e quello scritto sono centrati in altezza entro 1 px; un test per ognuno che prima falliva; `cargo test` verde
  note: due righe di codice con cause già trovate (Context): adatto a DeepSeek.
  Scheda: `clip_rect_margin = 0.0` nello stile della cornice prima della `ScrollArea` (`:3607`), solo lì. Filtro: `.vertical_align(Align::Center)` (`:4408`). Lo scrim resta sotto la finestra (L1). Gli altri campi di testo e le altre finestre si rifanno in 2.5: non toccarli.
  Controllare anche una finestra larga 360 px, dove `.max(96.0)` (`:4238`) può far uscire i poster di lato: se succede, correggerlo qui.
- T8 | done | title: Prova completa: verificare la Home con 36 cataloghi e costruire l'app da provare | coder: none | deps: T3, T4, T5, T6, T7 | files: HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: phase-ends/phase-1.4/tasks/T6.md | done-when: `cargo test` è verde; `target/trial/release/streamfast.exe`, con libmpv incorporata, supera `--smoke-test` in cartelle temporanee; `--mock-demo` parte e resta aperto senza errori; il riassunto riporta il percorso completo dell'exe, il massimo di richieste insieme e di poster in memoria visti nei test, e i quattro punti di prova; il numero di test in `HOW_WE_WORK.md` è aggiornato
  note: nessun codice da scrivere; un difetto trovato qui diventa un task nuovo per DeepSeek, non una correzione al volo.
  Build come in 1.4 (T2, T6): copiare la `libmpv-2-1.2.0.dll` della cartella dati locale in `assets/libmpv-2.dll`, poi `cargo build --release --target-dir target/trial` con `tools/run.sh`. L'exe dice ancora 1.2.0: solo il percorso lo distingue da quello installato. Se la StreamFast in uso blocca il file, usare un'altra cartella sotto `target/`, mai chiudere l'app dello sviluppatore.
  Nessun agente usa le cartelle vere dell'app né apre `config.json`. Nessuna ricerca copre questo task: la ricetta è nei riassunti citati.
- T9 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.1/ | coder: none | deps: T8 | done-when: ciò che serve ancora al progetto da .run/2.1/ è al suo posto nel repo e `assets/libmpv-2.dll` è stata tolta
  note: nessuna ricerca copre questo task. Non cancellare `target/trial/`: contiene l'exe da provare alla chiusura.

## Risks

- Il server finto non prova nulla su un'istanza vera. Che cosa arriva per "Film", "Serie TV" e "More Like This" si sa solo dalla prova dello sviluppatore, punto 2.
- Il nome `livetv` viene dalla documentazione di AIOStreams (R0-001); la seconda ricerca non lo ha ritrovato nel sorgente (R2.1-009). Se "Easy TV" compare ancora, la prova lo dice subito e si corregge T1.
- Un'istanza può avere un tetto suo al numero di cataloghi o alle richieste ravvicinate: non trovato nessun valore predefinito per le seconde. Il tetto di 4 è una costante sola, facile da abbassare.
- Con un indirizzo Stremio due cataloghi con lo stesso id, uno di film e uno di serie, condividono la stessa riga, perché le righe usano solo l'id. Succede già oggi e non riguarda Jellyfin, dove gli id sono unici: fuori da questa fase.
- Ogni catalogo mostra al massimo 60 titoli, come oggi: le pagine successive non fanno parte di questa fase.
- `src/ui.rs` è toccato da sei task: girano uno alla volta, e i numeri di riga di Interfaces valgono per il commit `28882dd`. Dopo T3 cercare per nome.
- I titoli simili nascono dai titoli già caricati: con il caricamento a richiesta, appena aperta l'app possono essere meno vari di quanto saranno dopo aver scorso.

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-29 router: T2 next -> done
- 2026-12-29 router: T3 next -> done
- 2026-12-29 router: T4 next -> done
- 2026-12-29 router: T5 next -> done
- 2026-12-29 router: T6 next -> done
- 2026-12-29 router: T7 next -> done
- 2026-12-29 router: T8 next -> done
- 2026-12-29 router: T9 next -> done

