# Phase 2.3 — Loghi e immagini: mostrare il logo del titolo e le immagini orizzontali giuste, presto        (implements GENERATION_PLAN.md phase 2.3)
Milestone: banner e scheda mostrano il logo del titolo non deformato, Continua a guardare mostra l'immagine dell'episodio o quella orizzontale del film, e se manca la chiave TMDB l'app lo dice; lo sviluppatore lo controlla sulla propria istanza con i punti del Context
Approved: 2026-12-30   Planner: claude-sonnet-5-6/medium   Plan-hash: 1585d596c4101b0a03d73ac6736aadbeb521e4609e58bcffb77ad07870b98cd0

## Context

Situazione letta nel repo il 2026-12-30 (commit `c004b4a`):

- Richieste dello sviluppatore: logo del titolo al posto del testo nella scheda, "senza stretcharlo", e nel banner (I5, I10); immagini che arrivano presto (I5); in "Continua a guardare" l'immagine dell'episodio per gli episodi e quella orizzontale per i film (I7).
- Il client legge solo `Primary` e il primo sfondo (`src/aiostreams.rs:1421-1450`). `Logo`, `Thumb` e le immagini della serie sugli episodi arrivano già negli elenchi, secondo il codice di AIOStreams (R2.3-004, R0-001), e vengono ignorati.
- "Continua a guardare" ritaglia `Primary` in un riquadro 304x171 (`src/ui.rs:6766`): per gli episodi è il fotogramma, per i film è il poster ritagliato.
- Tre strade diverse per scaricare immagini: i poster hanno un tetto (6 insieme, 400 in memoria), gli sfondi nessuno, gli episodi 6 per ogni apertura (`src/ui.rs:1219`, `:1247`, `:6309`).
- La cache su disco c'è già (`src/cache.rs:50`), senza limite di spazio, e nessun pulsante la svuota. La chiave è l'indirizzo completo, che contiene il token della sessione: se il server dà un token nuovo a ogni accesso, la cache non serve mai alla riapertura.
- Due difetti sul token (L2), trovati preparando questo piano. Primo: `catalogs.json` conserva gli indirizzi delle immagini con `api_key=<token>`. Secondo: l'istanza risponde alle immagini con un rinvio (302) verso TMDB, Metahub o altri siti, e il client segue il rinvio lasciando `X-Emby-Token` e `X-Emby-Authorization` nella richiesta: `ureq` toglie solo `Authorization` (`ureq-proto-0.7.3/src/client/redirect.rs:90-103`). Il token della sessione arriva quindi a siti estranei.
- `fetch_tmdb_credentials` (`src/aiostreams.rs:2452`) cerca la chiave in `data` e non in `data.userData`, scrive l'indirizzo dell'istanza negli errori e non è chiamata da nessuno. `config.json` ha ancora un campo `tmdb_api_key`, letto e riscritto senza uso (`src/ui.rs:417`, `:704`).
- Vincoli ereditati: L1; L2 (password, token e chiavi, TMDB compresa, mai in log, errori, cache, test o commit; indirizzo dell'istanza mai in errori, test o commit); test e agenti mai sull'istanza reale; codice nuovo in file nuovi; nessuna attesa sul thread dell'interfaccia; testi in italiano; nessuna libreria nuova.
- Coder: solo `opencode-go/deepseek` (R1). Se fallisce: trovare la causa, correggere il brief, ritentare 2 volte; poi `blocked`.
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash. Oggi `cargo test` passa con 312 test. Ogni task che ne aggiunge aggiorna il numero in `HOW_WE_WORK.md`.
- La nuova Home si disegna nella 2.4: qui banner, scheda e righe tengono posizione, colori e misure di oggi. Cambiano solo le immagini e il titolo che diventa logo.

### Prove ancora aperte

La fase 2.2 è stata chiusa sulla parola dello sviluppatore prima della sua prova. I sette punti di `phase-ends/phase-2.2/tasks/T6.md` (tre della 2.2, quattro della 2.1) non sono stati provati: nessun task li dà per buoni. `target/trial/release/streamfast.exe` resta al suo posto finché non riferisce. L'exe di questa fase contiene anche 2.1 e 2.2, quindi i sette punti si possono provare anche lì. Se riferisce un difetto durante la fase, Claude lo porta come modifica al piano.

### Versione intermedia

Esce dopo questa fase (R37) con numero 1.3.0, perché porta funzioni nuove.

- È un task di questa fase, T9, per numero di versione, novità, controllo dei segreti ed exe di prova.
- L'etichetta `v1.3.0` non è un task. Claude la crea sul commit di T9 dopo la conferma della milestone e dopo l'esito dei sette punti rimasti; poi dà la riga pronta `! git push origin main v1.3.0` (R8). Prima ripete il controllo dei segreti, perché dopo T9 arrivano altri commit.
- Chi passa dalla 1.2.0 alla 1.3.0 scarica ancora senza controllo dell'impronta. Dopo la pubblicazione si verifica che GitHub riporti `digest` per ogni file: senza, gli aggiornamenti dalla 1.3.0 in poi si rifiutano.

### Prova dello sviluppatore (Claude la presenta alla domanda di chiusura, con il percorso dell'exe di T9)

Prima chiudere la StreamFast aperta, poi avviare l'exe di prova.

1. Il banner in Home mostra il logo del titolo, con le proporzioni giuste e ben leggibile.
2. Apri le schede di quattro o cinque film e serie: c'è il logo; dove manca c'è il nome scritto.
3. In "Continua a guardare" un episodio mostra la sua immagine e un film quella orizzontale. Nessun poster tagliato.
4. Scorri in fretta la Home, poi apri una scheda: le immagini che guardi arrivano per prime.
5. Chiudi e riapri: le immagini già viste compaiono quasi subito.
6. In Impostazioni, "Informazioni": c'è scritto se la chiave TMDB della tua istanza è stata trovata, e c'è la citazione di TMDB.
7. I sette punti rimasti dalle fasi 2.1 e 2.2, se non li hai già provati.

## Rationale

- Ordine: server finto e misura di partenza (T1), poi il trasporto delle immagini (T2) e i dati (T3), poi la coda unica (T4), poi ciò che si vede (T5, T6), infine TMDB (T7, T8), che è solo un ripiego. T9 rimisura e prepara la versione.
- La misura si fa prima di toccare il codice: dopo, il confronto non è più possibile.
- T2 viene prima dei loghi perché ogni immagine nuova moltiplicherebbe gli invii del token a siti estranei.
- Indirizzi delle immagini senza token: la rotta di AIOStreams non lo richiede (R2.3-004) e il client lo manda già nell'intestazione, solo all'istanza. Così la cache vale anche dopo un nuovo accesso e il token non finisce su disco.
- Una sola coda per tutte le immagini, con tre livelli: banner e scheda aperta, poi ciò che si vede, poi ciò che sta per comparire. Con code separate un tetto unico non esiste.
- Limite in memoria in byte e non in numero: uno sfondo pesa quanto molti poster.
- Ripieghi come elenco ordinato di indirizzi per ogni immagine: chi scarica prova il successivo se uno manca. Episodio: immagine propria, `Thumb` della serie, sfondo della serie. Film: `Thumb`, sfondo. In fondo una scheda con il nome, mai il poster.
- `Thumb` prima dello sfondo per i film: è l'immagine che l'istanza prepara per i riquadri orizzontali.
- Logo assente, illeggibile o quasi nero: si scrive il titolo. Un logo nero sul fondo scuro dell'app non si vedrebbe; ricolorarlo altererebbe un marchio.
- TMDB si interroga solo per banner, scheda aperta e schede visibili di "Continua a guardare", e solo se l'istanza non manda l'immagine. Mai per intere righe di catalogo.
- Avviso sulla chiave mancante: una volta per avvio, la prima volta che un'immagine in vista avrebbe avuto bisogno di TMDB, più una riga sempre presente nelle Informazioni. Se l'istanza manda tutto, un avviso sarebbe solo un disturbo.
- `tmdb_api_key` esce da `config.json`: la chiave non va mai su disco. I file esistenti si caricano ancora e il campo sparisce al primo salvataggio. Nessuna funzione lo usava.
- Etichetta fuori dai task: messa prima della prova sull'istanza vera segnerebbe forse una versione da correggere.

## Interfaces

Letti nel codice al commit `c004b4a` (R2.3-001, R2.3-002, più la lettura diretta dei punti principali). R2.3-001 sbaglia dove dice che non esistono server Jellyfin finti nei test: sono elencati sotto.

Tipi, `src/types.rs`:
- `CatalogItem` `:90` (`Debug, Clone, PartialEq`, senza serde): `id`, `media_type`, `name`, `poster: Option<String>`, `backdrop: Option<String>`, `poster_shape`, `description`, `release_info`, `imdb_rating`, `progress_percent`, `genres`, `cast`, `poster_rgba`, `resume_position_secs`
- costruzioni letterali da aggiornare con un campo nuovo: `src/aiostreams.rs:842`, `:885`, `:1477`; `src/cache.rs:238`, `:377`; `src/page_titles.rs:52`; test in `src/ui.rs:7999`, `:8121`, `:8199`, `:8518`, `:9275`, `:10340`, `:16279`
- `Episode` `:78` con `image_url: Option<String>` `:86`; `ImageRgba { width: u32, height: u32, pixels }` `:27`; `AioConfig.tmdb_api_key: Option<String>` `:20`

Client, `src/aiostreams.rs`:
- `struct JfItem` `:238-278`: `image_tags: Option<serde_json::Value>` (`ImageTags`), `backdrop_image_tags: Vec<String>`, `series_id`, `series_name`, `index_number`, `parent_index_number`. Mancano `ParentLogoItemId`, `ParentLogoImageTag`, `ParentThumbItemId`, `ParentThumbImageTag`, `ParentBackdropItemId`, `ParentBackdropImageTags`, `ProviderIds`
- `fn jf_map_item(&self, it: JfItem, token: &str, fallback_type: &str) -> CatalogItem` `:1421-1493`: poster `{base}/Items/{id}/Images/Primary?tag={t}&maxWidth=300&quality=78&api_key={tok}`, sfondo `.../Images/Backdrop/0?tag={t}&maxWidth=960&quality=78&api_key={tok}`; chiamata da `:746`, `:1417`, `:1515`
- `pub fn fetch_resume_list(&self, profile_id: Option<&str>) -> Result<ResumeList, String>` `:689-757`: `Fields=Overview,CommunityRating,ProductionYear,ImageTags,BackdropImageTags,Genres,People`; per gli episodi il nome diventa `{serie} · S{s}E{e}`; il poster passa a 560 con una sostituzione di testo `:751-753`
- `fn jf_fetch_episodes(&self, series_id: &str, season_id: &str, fallback_season_num: u32) -> Result<Vec<Episode>, String>` `:1076`: indirizzo di `Primary` sempre presente e senza `tag` `:1106-1111`
- `fn jf_fetch_catalog` `:1495`, `fn jf_search` `:1402`; avatar dei profili con `api_key` `:1321`. `:1552` è l'indirizzo del video, che deve tenere `api_key`: non toccarlo
- `pub fn fetch_image(&self, url: &str) -> Result<ImageRgba, String>` `:1131-1155`: cache su disco esclusa per `127.0.0.1` e `localhost`; `fn fetch_image_network(&self, resolved: &str) -> Result<Vec<u8>, String>` `:1157`; `fn jf_get_bytes(&self, url: &str, token: Option<&str>) -> Result<Vec<u8>, HttpError>` `:1282`; `fn get_bytes(url, with_auth: bool)` `:1928`
- agente: connessione 4 s, risposta 8 s, corpo 8 s `:369-380`; `HttpError` `:1945`, `into_string` `:1954`, `from_ureq` `:1980`
- `pub fn fetch_tmdb_credentials(&self) -> Result<(Option<String>, Option<String>), String>` `:2452-2484`; `fn instance_origin(base_url: &str) -> String` `:2437`; errori con l'indirizzo `:2463`, `:2467`, `:2469`; nessuna chiamata
- strada Stremio: `CatalogMetaDto` `:121` legge solo `poster`; `fetch_catalog` `:865`

Cache, `src/cache.rs`:
- `cache_dir()` `:16`; `image_path_in(dir: &Path, url: &str)` `:50` (`images/<fnv1a64(url)>.img`); `load_image_bytes_in(dir: &Path, url: &str) -> Option<Vec<u8>>` `:54`; `save_image_bytes_in(dir: &Path, url: &str, bytes: &[u8])` `:59`
- `CachedCatalogItem` `:161-174`, copia separata senza valori iniziali: un campo nuovo vuole `#[serde(default)]`; `save_catalogs_in` `:182`, `load_catalogs_in` `:223`
- "Svuota cache" `src/ui.rs:2967-2977` e i due Disconnetti `:2564-2585`, `:2944-2963` non toccano `images/`

Coda e memoria:
- `src/posters.rs`: `MAX_OPEN_POSTERS: usize = 6` `:7`, `MAX_POSTERS: usize = 400` `:10`, `PosterShelf` `:16`: `with_limits(max_posters, max_open)` `:38`, `want(&mut self, id: &str, url: Option<&str>, visible: bool)` `:66`, `end_frame(&mut self, can_load: bool) -> Vec<(String, String)>` `:80`, `arrived(id: String, texture: TextureHandle)` `:134`, `failed(id: &str)` `:142`, `ended_for_old_connection()` `:148`, `clear()` `:158`, `evict()` `:168`
- `src/load_queue.rs`: `LoadQueue<T>` con `request`, `next`, `finish`, `forget`, `keep_waiting`, `clear`, `is_busy`, `open_count` `:4-76`

Interfaccia, `src/ui.rs`:
- `load_wanted_posters(&mut self, ctx)` `:1219`; `load_backdrop(&mut self, item: &CatalogItem, ctx)` `:1247`, chiamata da `:1060` e `:1696`; `load_episode_thumbs(&mut self, episodes: &[Episode], ctx)` `:1170`; `spawn_parallel_image_jobs` `:6309`
- `WorkerMsg`: `PosterLoaded` `:151`, `PosterFailed` `:157`, `BackdropLoaded` `:161`, `EpisodeThumbLoaded` `:177`; risposte vecchie scartate con `gen == self.generation`
- banner: `hero_item()` `:3309`; disegno da `:3490`, `HERO_H = 460.0` `:56`; titolo a 42 px `:3578-3586` in un riquadro largo metà banner
- scheda: `render_detail_modal` `:4037`; intestazione alta 240 (serie) o 210-320 (film); immagine `:4110-4121`, con il poster ritagliato se manca lo sfondo; titolo a 26 px, troncato, in `cta_rect` alto 96 px `:4163-4183`; immagine dell'episodio 134x76 `:4405-4447`
- Continua a guardare: `draw_landscape_row(...)` `:6360`, chiamata `:3682`; `draw_poster_card(ui, item, posters, backdrop, near, card_w, poster_h) -> bool` `:6736`, usata anche per i poster; barra di avanzamento già presente; `LANDSCAPE_W = 304.0`, `LANDSCAPE_H = 171.0` `:52-53`
- `start_screen_picture(&mut self, item_id: &str) -> Option<TextureHandle>` `:6108`: sfondo, altrimenti poster
- `cover_uv(tex_size: Vec2, rect_size: Vec2) -> Rect` `:7347`, `cover_uv_biased` `:7351`; nessun aiuto per "tutta l'immagine dentro lo spazio"; `texture_from_rgba` `:7488`
- avviso: `notice: Option<(String, Instant)>` `:268`, `render_notice` `:5969`, bordo rosso da errore; Informazioni: ramo `_` delle impostazioni da `:2978`

Server finti:
- `src/mock_server.rs`: `MockAioStreamsServer::start()` `:177`, solo Stremio e `/api/v1`; usato da `--mock-demo`, `--smoke-test` (`src/main.rs`) e molti test; `encode_png_rgba` `src/fixtures.rs:41`
- Jellyfin, solo nei test: `tests/jellyfin_metadata_test.rs`: `MockJellyfinServer` `:11`, `ScriptedJellyfinServer` `:192`, `handle_jf_conn` `:284`; `src/ui.rs`: `MockJfPlaybackServer` `:14275`, `make_jf_playback_app` `:14751`
- `make_test_app(player: Box<dyn MediaPlayer>) -> StreamFastApp` `src/ui.rs:7778`; `poster_shelf_frame` `:16814`, `wait_for_current_posters` `:16825`; `painted_titles` `:16317`, `painted_texture_ids` `:10586`

Server AIOStreams (R2.3-004, letto nel ramo `main`, non provato su un'istanza):
- film e serie: `ImageTags.Primary`, `Logo`, `Thumb`, `BackdropImageTags`; episodi: `Primary` solo se hanno un'immagine propria, più `ParentLogo*`, `ParentThumb*`, `ParentBackdrop*`, `SeriesPrimaryImageTag`. Che anche `Items/Resume` li mandi non è confermato
- `GET /Items/{id}/Images/{tipo}?tag=&maxWidth=`: 302 verso la fonte, 404 senza corpo se manca; nessun token richiesto; `quality` ignorato
- `ProviderIds` con `Imdb` e `Tmdb` sempre presenti su film e serie
- `GET /api/v1/user` con `Basic uuid:password`: `data.userData.tmdbApiKey` e `data.userData.tmdbAccessToken`, in chiaro e facoltativi

TMDB (R2.3-005):
- `GET https://api.themoviedb.org/3/movie|tv/{id}/images?include_image_language=it,en,null`: `logos[]`, `backdrops[]` con `file_path`, `iso_639_1`, `width`, `height`, `vote_average`; `/3/tv/{id}/season/{s}/episode/{e}/images`: `stills[]`; `/3/find/{imdb}?external_source=imdb_id`: `movie_results`, `tv_results`
- autorizzazione: `tmdbAccessToken` come `Bearer`, oppure `tmdbApiKey` come `api_key`. Che i due nomi corrispondano a questi due usi è dedotto dal nome
- immagini `https://image.tmdb.org/t/p/{size}{file_path}`: loghi `w500` (`.png` anche per gli SVG), sfondi `w1280`, episodi `w300`; circa 40 richieste al secondo, 429 da rispettare; cache al massimo 6 mesi

## Cookbook

- C0013: provare quali immagini si chiedono, si disegnano e si scartano (T4, T5, T6)
- C0012: provare che cosa si chiede scorrendo (T4)
- C0011: misurare le richieste contemporanee (T1, T4)
- C0005: errori senza indirizzo, uuid o password (T2, T7, T8)
- C0010: provare che cosa il client legge da un elenco del server (T3)
- C0008: avviso sopra ogni finestra (T7)
- C0017: schermata di avvio (T6)

## Research

- R2.3-001: client, tipi, cache, server finti (con l'errore segnalato in Interfaces)
- R2.3-002: come l'interfaccia scarica e disegna le immagini
- R2.3-003: sintesi delle ricerche precedenti e di come è stata preparata la 1.2.0
- R2.3-004: AIOStreams: immagini, identificativi, rotta delle immagini, chiave TMDB
- R2.3-005: TMDB: indirizzi, misure, limiti, citazione
- R0-001, R0-002, R0-004, R0-005: lavoro della generazione

## Developer decides

- (none)

## Triage

- P2.2-1: T9 -- l'exe nuovo va in una cartella diversa, quindi `target/trial/` resta intatta finché lo sviluppatore non riferisce sui sette punti

## Tasks

- T1 | done | title: Server finto e misura: provare loghi ed episodi senza istanza e misurare i tempi di oggi | coder: opencode-go/deepseek | files: src/mock_jellyfin.rs, src/lib.rs, src/main.rs, src/ui.rs, README.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-001, R2.3-002, R2.3-004 | done-when: `cargo run -- --mock-demo-jellyfin` apre l'app su un server Jellyfin finto con Home, "Continua a guardare", schede, stagioni ed episodi, senza rete; il server risponde alle immagini con un 302 verso un secondo indirizzo locale, con un ritardo impostabile, e registra richieste e intestazioni; un test di misura, escluso dal giro normale, stampa il tempo tra il primo fotogramma della Home e l'arrivo di sfondo del banner, logo e tutte le immagini in vista, il numero di richieste e il massimo contemporaneo; i numeri di oggi sono nel riassunto del task; `cargo test` verde
  note: server finto e misura descritti per intero: adatto a DeepSeek. Due brief: prima il server con i suoi test, poi demo e misura.
  Casi da avere tra i titoli: logo largo, logo alto, logo quasi nero, logo con margine trasparente, nessun logo; film con `Thumb`, solo con sfondo, senza niente; episodio con e senza immagine propria; un'immagine che risponde 404. Immagini generate con `encode_png_rgba`, mai loghi veri.
  Prevedere anche `/api/v1/user` con e senza chiave (valore inventato) e le rotte TMDB usate in T8, sullo stesso server.
  `MockAioStreamsServer`, `--mock-demo` e `--smoke-test` restano come sono: la CI e molti test li usano. Il ritardo serve perché in locale tutto arriva subito: usare lo stesso valore qui e in T9.
- T2 | done | title: Immagini senza token: non mandarlo ad altri siti né scriverlo su disco, cache valida tra sessioni | coder: opencode-go/deepseek | deps: T1 | files: src/aiostreams.rs, src/cache.rs, src/ui.rs, tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-001, R2.3-004 | done-when: dopo un rinvio verso un altro indirizzo la richiesta non contiene `X-Emby-Token`, `X-Emby-Authorization` né `Authorization`, provato con il secondo indirizzo di T1; verso l'istanza il token parte ancora; nessun indirizzo di immagine contiene `api_key` e `catalogs.json` non ne contiene più, nemmeno partendo da un file vecchio; due sessioni con token diversi usano lo stesso file di cache; la cache delle immagini ha una cartella iniettabile, un limite di spazio che toglie prima i file usati da più tempo e un'età massima sotto i 6 mesi, applicati in sottofondo; "Svuota cache" e Disconnetti la svuotano; gli indirizzi dei video sono invariati; `cargo test` verde
  note: regole precise e provabili con un server che registra le intestazioni: adatto a DeepSeek.
  Seguire i rinvii a mano, con un numero massimo di passaggi: le intestazioni dell'istanza valgono solo per lo stesso schema, host e porta. Verificare nel sorgente di `ureq` 3.6.1 come si ferma al primo 302. Un rinvio relativo va risolto.
  Ripulire i vecchi indirizzi al caricamento di `catalogs.json`. I file di cache con la vecchia chiave li toglie il limite di spazio.
  La cartella iniettabile sostituisce il controllo su `127.0.0.1`: nei test e nelle modalità dimostrative è assente. Limite proposto: 300 MB, costante. Un salvataggio interrotto non deve lasciare un'immagine rotta per sempre: file provvisorio e rinomina, e un file illeggibile si scarta e si richiede.
- T3 | done | title: Dati delle immagini: leggere logo, immagine orizzontale e immagini della serie dagli elenchi | coder: opencode-go/deepseek | deps: T2 | files: src/types.rs, src/aiostreams.rs, src/cache.rs, src/page_titles.rs, src/ui.rs, tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-001, R2.3-004 | done-when: ogni titolo porta l'indirizzo del logo e un elenco ordinato di immagini orizzontali: episodio con immagine propria, `Thumb` della serie, sfondo della serie; film e serie con `Thumb`, sfondo; mai il poster; un episodio usa come sfondo quello della serie; catalogo, ricerca e "Continua a guardare" fanno lo stesso numero di richieste di prima; un `catalogs.json` della 1.2.0 si carica ancora e uno nuovo conserva i campi nuovi; un campo assente o di forma inattesa non fa perdere l'elenco; `cargo test` verde
  note: lettura di campi con esempi JSON, prova diretta: adatto a DeepSeek. Dare nel brief l'elenco delle costruzioni letterali di `CatalogItem`.
  Le immagini della serie usano l'identificativo in `Parent*ItemId`, non quello dell'episodio. Senza `Primary` nell'episodio l'indirizzo si chiede lo stesso, senza `tag`: il server prova un suo ripiego e altrimenti risponde 404.
  Togliere la sostituzione di testo a `src/aiostreams.rs:751-753`: la larghezza giusta si chiede costruendo l'indirizzo. Sfondo del banner fino a 1280.
  Leggere anche `ProviderIds` (serve a T8). Strada Stremio: `logo` e `background` da `CatalogMetaDto`, se ci sono.
- T4 | done | title: Coda unica: scaricare prima le immagini in vista, con un solo tetto per tutte | coder: opencode-go/deepseek | deps: T3 | files: src/posters.rs, src/load_queue.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-002, phase-ends/phase-2.1/tasks/T4.md | done-when: poster, sfondi, loghi, immagini orizzontali ed episodi passano dalla stessa coda; il server finto non vede mai più richieste di immagini insieme del tetto, nemmeno aprendo una scheda durante lo scorrimento; l'ordine è banner e scheda aperta, poi ciò che si vede, poi ciò che è vicino; ciò che esce dalla vista prima di partire non parte; ogni immagine prova i suoi indirizzi in ordine; la memoria ha un limite in byte e ciò che si vede non viene mai scartato; le immagini troppo grandi vengono rimpicciolite fuori dal thread dell'interfaccia; risposte di una connessione vecchia ignorate; `load_backdrop`, `load_episode_thumbs` e `spawn_parallel_image_jobs` non aprono più thread propri; `cargo test` verde
  note: due brief per DeepSeek: prima la coda in `src/posters.rs` con i suoi test, poi il passaggio degli usi in `src/ui.rs`.
  Chiave = tipo di immagine più identificativo del titolo: lo stesso titolo ha poster, sfondo e logo.
  Trappola: nella coda di oggi un'immagine va chiesta a ogni fotogramma in cui serve, altrimenti viene scartata. Vale anche per il banner e la scheda, che oggi chiedono una volta sola.
  Un episodio si chiede quando la sua riga è in vista o vicina. Tetto iniziale 6, come oggi: si cambia solo se la misura di T1 mostra un guadagno. Limite in memoria proposto: circa 200 MB, quanto i 400 poster di oggi.
  Test esistenti da tenere: `test_posters_a` fino a `test_posters_h`, `test_backdrop_is_asked_only_for_the_banner_title`.
- T5 | done | title: Logo del titolo: mostrarlo in proporzione nel banner e nella scheda, altrimenti il nome scritto | coder: opencode-go/deepseek | deps: T4 | files: src/title_logo.rs, src/lib.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-002 | done-when: banner e scheda mostrano il logo intero, con il rapporto tra larghezza e altezza originale, dentro uno spazio massimo; logo assente, non scaricabile, illeggibile o quasi nero mostra il nome come oggi; mentre il logo arriva lo spazio è già riservato e niente si sposta; se tarda più di un secondo compare il nome, sostituito dal logo all'arrivo; "Riproduci" e i testi sotto restano dentro banner e scheda anche in una finestra piccola; provato per logo largo, alto, quasi nero, con margine trasparente e mancante; `cargo test` verde e l'esperto ha guardato banner e scheda nella demo di T1
  note: misure e regole decise qui, quindi adatto a DeepSeek; l'aspetto lo guarda l'esperto, con immagini catturate dalla demo.
  Spazio massimo proposto: banner 420x130, scheda 320x72, allineato a sinistra dove oggi c'è il titolo. Il logo non si ingrandisce oltre la sua misura reale.
  Il margine trasparente si taglia e la luminosità si misura quando l'immagine viene letta, fuori dal thread dell'interfaccia; contano solo i punti visibili.
  Con il logo il nome resta disponibile passando il mouse. Le altre finestre continuano a usare il testo.
- T6 | done | title: Continua a guardare: mostrare l'immagine dell'episodio o quella orizzontale del film, mai il poster ritagliato | coder: opencode-go/deepseek | deps: T4 | files: src/ui.rs, src/start_screen.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-002, R2.3-004 | done-when: nella riga un episodio mostra la propria immagine, altrimenti quella orizzontale della serie; un film mostra quella orizzontale; se non ce n'è nessuna la scheda ha il nome su fondo scuro; un'immagine più alta che larga viene saltata e si prova la successiva; nessun caso disegna il poster, provato per ognuno; nome, barra di avanzamento, menu e clic invariati; la schermata di avvio e l'intestazione della scheda usano sfondo, poi immagine orizzontale, e solo in ultimo il poster; `cargo test` verde
  note: casi elencati e provabili con il server di T1: adatto a DeepSeek.
  `draw_poster_card` serve anche alle righe di poster: quelle non cambiano. Oggi, se lo sfondo è già in memoria, copre l'immagine della riga (`src/ui.rs:6752`): un episodio deve comunque mostrare la propria.
  Se l'istanza reale non manda le immagini della serie in `Items/Resume` (non confermato), la riga ripiega sull'immagine dell'episodio o sul nome: scriverlo tra i risultati.
- T7 | done | title: Chiave TMDB: leggerla dall'istanza, dire se manca e citare TMDB nelle Informazioni | coder: opencode-go/deepseek | deps: T3 | files: src/aiostreams.rs, src/tmdb.rs, src/lib.rs, src/types.rs, src/config.rs, src/mock_server.rs, src/ui.rs, assets/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-001, R2.3-004, R2.3-005 | done-when: la chiave si legge da `data.userData`, una volta per connessione e fuori dal thread dell'interfaccia; vive solo in memoria e sparisce con Disconnetti; un test cerca il valore inventato in config, cache, messaggi e stampa di debug e non lo trova; gli errori non contengono indirizzo, uuid, password o chiave; Impostazioni, "Informazioni" dice se la chiave c'è, manca o non si è potuta leggere, spiega a che cosa serve e dove si mette, e riporta logo e citazione di TMDB; un avviso senza colore d'errore compare al massimo una volta per avvio, solo se un'immagine in vista ne aveva bisogno; un `config.json` con `tmdb_api_key` si carica e al salvataggio il campo sparisce; `cargo test` verde
  note: lettura, stati e testi definiti: adatto a DeepSeek. L'esperto dà i testi italiani nel brief.
  "Manca" e "non si è potuta leggere" sono due stati diversi: una rete lenta non deve far dire che la chiave manca. Vale anche per un'istanza che non risponde a `/api/v1/user`.
  Il segnale "un'immagine ne aveva bisogno" lo fornisce la coda di T4, per banner, scheda aperta e "Continua a guardare".
  Citazione: due testi diversi nelle ricerche (R0-005, R2.3-005). L'esperto prende quello in vigore dalla pagina dei termini di TMDB tramite un ricercatore e lo lascia in inglese, con la traduzione sotto. Il logo ufficiale va in `assets/`, scaricato una volta, più piccolo di quello di StreamFast.
  Test da adattare: `src/config.rs:138-153`.
- T8 | done | title: Ripiego TMDB: cercare lì solo loghi e immagini che l'istanza non manda | coder: opencode-go/deepseek | deps: T5, T6, T7 | files: src/tmdb.rs, src/posters.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-005, R2.3-004 | done-when: con la chiave, un titolo senza logo o senza immagine orizzontale la riceve da TMDB in banner, scheda aperta e "Continua a guardare"; se l'istanza manda l'immagine, o se la chiave manca, a TMDB non parte nessuna richiesta; nessuna richiesta per le righe di catalogo; logo scelto in italiano, poi inglese, poi senza lingua; un titolo cercato una volta non si cerca più nella sessione, anche se non ha trovato nulla; un 429 ferma le ricerche per un po' senza messaggi; chiave rifiutata indicata nelle Informazioni; l'indirizzo con la chiave non finisce in errori, cache o log; a TMDB non arrivano intestazioni dell'istanza; `cargo test` verde
  note: due indirizzi, regole di scelta e server finto pronto da T1: adatto a DeepSeek.
  Preferire `tmdbAccessToken` nell'intestazione; con la sola `tmdbApiKey` la chiave sta nell'indirizzo, quindi gli errori non riportano mai l'indirizzo.
  Identificativo: `ProviderIds.Tmdb`, altrimenti `Imdb` con `/3/find`. Per un episodio serve quello della serie: se non arriva con l'episodio, si chiede una volta il titolo della serie all'istanza; stagione e numero ci sono già.
  Le immagini scaricate passano dalla coda di T4 e dalla cache di T2, che le tiene meno di 6 mesi. L'indirizzo di TMDB deve essere sostituibile nei test: nessun test esce in rete.
- T9 | done | title: Prova completa e versione 1.3.0: rimisurare i tempi e preparare novità ed exe di prova | coder: opencode-go/deepseek | deps: T8 | files: Cargo.toml, Cargo.lock, .github/workflows/build.yml, RELEASE_NOTES.md, README.md, HOW_WE_WORK.md, scripts/check_secrets.py | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.3-003, phase-ends/phase-2.2/tasks/T6.md, phase-ends/phase-1.4/tasks/T1.md | done-when: `cargo test` verde; la misura di T1, con lo stesso ritardo, è ripetuta almeno tre volte e i tempi prima e dopo sono nel riassunto insieme alla prova di riapertura con la cache piena; il numero è 1.3.0 in `Cargo.toml`, `Cargo.lock` e nei due punti di `build.yml` `:150`, `:152`; `RELEASE_NOTES.md` è riscritto con le sole novità dalla 1.2.0; `target/trial-2.3/release/streamfast.exe` supera `--smoke-test` in cartelle vuote e `target/trial/` è intatta; il controllo dei segreti sui commit non pubblicati dà zero e stampa solo conteggi; il riassunto riporta i punti da provare
  note: DeepSeek scrive il numero di versione e `scripts/check_secrets.py`; misura, compilazione, novità e controllo sui dati veri li fa l'esperto.
  `scripts/check_secrets.py`: cerca in file e messaggi dei commit tra `origin/main` e `HEAD` indirizzo, uuid, password e chiave presi dal `config.json` indicato, e dice solo quante volte. Serve a ogni release e Claude lo ripete prima dell'etichetta; quello della 1.2.0 stava in una cartella temporanea ed è andato perso. Il coder lo prova solo con un config inventato e non apre mai quello vero. Se l'istanza è tra quelle pubbliche elencate nell'app, il suo indirizzo compare per forza in `src/ui.rs`: contarlo a parte.
  Se una misura è peggiore di prima, va scritto e se ne cerca la causa: non si cambia il modo di misurare.
  Novità in italiano semplice: cataloghi (2.1), ripresa e aggiornamento verificato (2.2), loghi e immagini (2.3). Niente numeri di fase. Dire solo ciò che è provato, e che il controllo degli aggiornamenti vale da questa versione in poi.
  Compilazione separata con la cartella di destinazione `target/trial-2.3`; libmpv incorporata come nel T6 della 2.2, poi tolta da `assets/`. Tenere l'exe e cancellare il resto di quella cartella. Nessuna etichetta e nessun push qui.
- T10 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.3/ | coder: none | deps: T9 | done-when: ciò che serve ancora da `.run/2.3/` è al suo posto nel repo; `assets/libmpv-2.dll` non c'è; `target/trial/` e l'exe in `target/trial-2.3/` sono intatti

## Risks

- L'istanza dello sviluppatore potrebbe non mandare loghi o immagini orizzontali per molti titoli: dipende dai metadati che ha configurato, e si vede solo lì. Il ripiego è TMDB, se la chiave c'è.
- Le immagini senza token si basano sul codice pubblico di AIOStreams. Un'istanza vecchia o modificata potrebbe rifiutarle prima dell'accesso. Il token resta nell'intestazione verso l'istanza, quindi il rischio riguarda solo la Home mostrata dalla cache prima di collegarsi: punto 5 della prova.
- La coda unica (T4) tocca poster, sfondi ed episodi insieme ed è il task più delicato. I test dei poster della 2.1 fanno da rete; se un brief non basta, si divide per tipo di immagine.
- I tempi misurati con il server finto dicono se l'app chiede le cose nell'ordine giusto, non quanto è veloce l'istanza vera.
- I sette punti della 2.1 e 2.2 sono ancora da provare: un difetto lì cambia il codice su cui poggia questa fase, in particolare "Continua a guardare", e sposta la versione intermedia.
- Un logo scuro ma non nero può restare poco leggibile: la soglia si sceglie con loghi finti e si corregge dopo la prova reale.

## Changes
- 2026-12-30 router: T1 next -> done
- 2026-12-30 router: T2 next -> done
- 2026-12-30 router: T3 next -> done
- 2026-12-30 router: T4 next -> done
- 2026-12-30 router: T5 next -> done
- 2026-12-30 router: T6 next -> done
- 2026-12-30 router: T7 next -> done
- 2026-12-30 router: T8 next -> done
- 2026-12-30 router: T9 next -> done
- 2026-12-30 router: T10 next -> done
