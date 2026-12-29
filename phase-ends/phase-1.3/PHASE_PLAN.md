# Phase 1.3 — Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti        (implements GENERATION_PLAN.md phase 1.3)
Milestone: ogni opzione nelle Impostazioni ha un effetto visibile e, se il server non risponde, cataloghi, stagioni, episodi e versioni mostrano un messaggio in italiano invece di una lista vuota. Si prova con l'app vera: `& "$HOME\.cargo\bin\cargo.exe" run`, poi si spegne il Wi-Fi e si aprono un film e una serie mai aperti prima
Approved: 2026-12-29   Planner: claude-sonnet-5-6/medium   Plan-hash: 073479139468c69c19a5a575115a0855d8915e6c076b82cad6b412eadd96a004

## Context

Situazione letta nel codice il 2026-12-29 (commit `d68c04f`):

- `status_text` non viene mai disegnato; `error_text` si vede solo nella schermata di accesso (`src/ui.rs:2747`). Se un catalogo, una stagione, un episodio o le versioni falliscono, l'utente vede una lista vuota o "Nessun ..." (R1.3-002).
- I testi d'errore del client sono in inglese e contengono l'indirizzo completo (`src/aiostreams.rs:1049`, `:1674`). Sulla strada Stremio l'indirizzo contiene uuid e password (`stremio_prefix`, `:1639`). Prima di mostrarli vanno ripuliti.
- "Etichette sui poster" salva un valore mai letto (`src/ui.rs:2429`).
- "Volume iniziale" vale solo finché l'app resta aperta: all'avvio il volume è fisso a 100 (`src/ui.rs:514`) e il valore salvato non viene applicato. Trovato preparando questo piano; serve al milestone.
- Le altre opzioni (avvio automatico, lingue audio e sottotitoli, Top 10) hanno un lettore nel codice (R1.3-001).
- `open_and_play` prende l'id da `selected_*`, che si azzera chiudendo l'elenco: la posizione finisce sulla serie. "Aggiorna" ha lo stesso difetto e in più rilegge `streams_cache` senza scaricare.
- I due avvisi del compilatore sono oggi a `src/ui.rs:2133` e `:2242`: erano `:2020` e `:2129` prima della fase 1.2. Lint `float_literal_f32_fallback`, visto con `cargo check`.
- Preferito, visto, mi piace e rimozione da Continua a guardare scartano l'errore (`let _ =`, `src/ui.rs:5186-5203`). La rimozione toglie la scheda subito, anche se poi il server rifiuta.
- Vincoli ereditati: decisioni di `docs/PRE_PA3_STATE.md`, "Decided, not to be undone"; nessuna nuova dipendenza; nessun refactor; `src/ui.rs` non si divide; testi dell'app in italiano, commenti in inglese; push solo dello sviluppatore.
- Coder: solo `opencode-go/deepseek`, mai il coder Claude. Se fallisce: trovare la causa, correggere il brief, ritentare DeepSeek (2 volte); poi `blocked`.
- `cargo` negli script degli agenti è `"$HOME/.cargo/bin/cargo.exe"`. Partenza: `cargo test` verde con 77 test, 50 con `--lib`.

## Rationale

- La casella si nasconde, ma codice TMDB, campi e valore in `config.json` restano (decisione dello sviluppatore): le etichette sono della prossima generazione. Così i file esistenti si caricano senza conversioni.
- Il testo dell'errore si traduce in un punto solo, nel client (T3), prima di mostrarlo (T4, T5, T6). Così nessuna schermata può stampare la password.
- Ogni errore sta accanto a ciò che manca: nell'elenco delle versioni, sotto "Episodi", nella pagina dei cataloghi. Si riusa il rosso già usato per la ricerca (`src/ui.rs:2878`).
- Un errore e una lista davvero vuota restano diversi: "Nessuna versione trovata." e simili rimangono quando il server risponde con zero elementi.
- Nessun pulsante "Riprova": non è stato chiesto. Per le versioni c'è "Aggiorna"; stagioni ed episodi si ricaricano chiudendo e riaprendo la scheda; per i cataloghi si riapre l'app. Il messaggio lo dice.
- Per preferito, visto, mi piace e rimozione non c'è una lista dove scrivere: serve un avviso breve in basso, che sparisce da solo. È l'unico elemento grafico nuovo.
- `status_text` resta com'è: toglierlo del tutto toccherebbe test e codice senza cambiare nulla per l'utente.
- Ordine: prima le correzioni piccole (T1, T2), poi il testo sicuro (T3), poi le schermate. Un task alla volta sullo stesso file.

## Interfaces

Esistenti (righe al commit `d68c04f`):
- `src/ui.rs:2279 fn render_settings_tab_content`; casella a `:2428-2434`, volume a `:2301-2311` · `:332 let mut default_volume = 100u8` · `:514 volume: 100.0` · `:287 volume: f32`
- `src/types.rs:3-25 struct AioConfig { base_url, uuid, password, .., tmdb_api_key: Option<String>, default_volume, poster_labels_enabled: Option<bool> }`, senza `deny_unknown_fields`
- `src/config.rs:37 load_config_at(&path) -> Option<AioConfig>`; test modello `:79 test_config_roundtrip_and_empty_url_rejection`
- `src/aiostreams.rs:307 const JF_AUTH_HEADER: &str`, usata a `:387 :483 :495 :502 :956 :1008 :1038 :1263`
- `src/aiostreams.rs:1663 fn get_bytes(&self, url: &str, with_auth: bool) -> Result<Vec<u8>, HttpError>` · `:1034 fn jf_get_bytes(&self, url: &str, token: Option<&str>)`, stesso ritorno · `enum HttpError { Status(u16), Other(String) }` · `fn into_string(self) -> String` (`:1685`)
- `src/aiostreams.rs:673 pub fn fetch_streams(&self, media_type: &str, item_id: &str) -> Result<Vec<StreamVersion>, String>`
- `src/aiostreams.rs:394 pub fn set_favorite(&self, profile_id: Option<&str>, item_id: &str, favorite: bool) -> Result<(), String>` · `:412 set_played(.., played: bool)` · `:430 set_rating_likes(.., likes: Option<bool>)` · `:461 remove_from_continue_watching(&self, profile_id: Option<&str>, item_id: &str)`, stesso tipo di ritorno
- `src/ui.rs:100 enum WorkerMsg` · `:1290 fn process_messages(&mut self, ctx: &egui::Context)`; rami d'errore: cataloghi `:1417`, Continua a guardare `:1384` (`if let Ok`), stagioni `:1482`, episodi `:1507`, versioni `:1588`
- `src/ui.rs:1105 fn load_streams(&mut self, media_type: &str, item_id: &str, label: &str, year: &str, ctx: &egui::Context)` · `:1116 fn load_streams_from(.., from_resume: bool, ctx)` · `:267 streams_cache: HashMap<String, Vec<StreamVersion>>` · `:263 versions_item_id: Option<String>`
- `src/ui.rs:1194 fn open_and_play(&mut self, stream: &StreamVersion, idx: Option<usize>)`; assegnazione a `:1204-1207`; unico uso a `:5084-5090`, `report_playback_stopped(&self, item_id: &str, position_secs: f64)`
- `src/ui.rs:4055 fn render_versions_modal`; "Aggiorna" `:4150`, `do_refresh` `:4431-4442`, elenco vuoto `:4187-4194` · in riproduzione l'elenco si riapre da "Scegli un'altra versione" (`:4628`)
- `src/ui.rs:893 fn load_seasons` · `:949 fn load_episodes` · `:859 fn clear_series_state`; "Nessun episodio disponibile." a `:3613`
- `src/ui.rs:3071` riga Continua a guardare · `:3122-3143` pagine Film e Serie · `:3146-3185` righe della Home
- `src/ui.rs:5171-5203` azioni del menu; `:5686 enum ItemAction { Favorite(bool), Played(bool), Like(Option<bool>), RemoveResume }`
- Test dell'interfaccia: `make_test_app` `:6571`, `collect_output` `:6722`, `run_frame` `:6731`, `run_settled_frame` `:6748`, `make_resume_card_app(auto_play) -> (StreamFastApp, MockLog)` `:8624`; si manda un `WorkerMsg` con `app.tx.send(..)` e poi `app.process_messages(&ctx)`

Nuovi (nomi indicativi), tutti in `src/ui.rs`:
- `versions_media_type: String`, impostato insieme a `versions_item_id`
- `streams_error`, `episodes_error`, `resume_error: Option<String>`; `catalog_errors: HashMap<String, String>` per id di catalogo
- `notice: Option<(String, Instant)>` e `WorkerMsg::ItemActionDone { profile_id, item_id, action, removed: Option<(usize, CatalogItem)>, res: Result<(), String> }`

## Cookbook

- C0002: provare un elenco di versioni ancora in caricamento senza rete (T2, T4)
- C0003: elenco che scorre fino a una riga (T2, solo se un test esistente diventa rosso)

## Research

- R0-003: pezzi scollegati, compreso TMDB
- R0-004: errori silenziosi e codice incompiuto; le sue righe sono vecchie, quelle attuali sono in R1.3-002
- R1.3-001: opzioni, config, id di riproduzione, "Aggiorna", strumenti di test. Due correzioni: gli avvisi sono a `:2133` e `:2242`; il volume salvato non viene applicato all'avvio
- R1.3-002: rami d'errore, punti dove disegnare, azioni che falliscono in silenzio

## Developer decides

- (none)

## Triage

- I2: T2 -- posizione dell'episodio e "Aggiorna" si correggono in T2; i due avvisi del compilatore, nella stessa nota, in T1
- P1.2-1: drop -- il testo è "niente": il task T6 della fase 1.2 non lasciava lavoro in sospeso

## Tasks

- T1 | done | title: Impostazioni oneste: nascondere le etichette, applicare il volume salvato, correggere versione e avvisi | coder: opencode-go/deepseek | files: src/ui.rs, src/config.rs, src/aiostreams.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib | reads: R1.3-001, R0-003 | done-when: "Etichette sui poster" non compare più, l'app parte con il volume salvato, `JF_AUTH_HEADER` porta la versione di `Cargo.toml`, `cargo check` non dà avvisi e un test prova che un `config.json` con `poster_labels_enabled` e `tmdb_api_key` si carica e si risalva con gli stessi valori
  note: quattro modifiche di poche righe, già individuate: adatta a DeepSeek.
  Casella: commento `// DISABLED:` come da regola H3; campo e salvataggio restano. Volume: `:514` usa `default_volume`. Versione: `concat!` con `env!("CARGO_PKG_VERSION")`, il tipo resta `&'static str`. Avvisi: `1.0_f32`.
  L'expert controlla nel codice che ogni altra opzione abbia davvero un effetto e lo scrive nel riassunto, una riga per opzione.
- T2 | done | title: Elenco versioni: salvare la posizione sull'episodio giusto e far scaricare davvero "Aggiorna" | coder: opencode-go/deepseek | deps: T1 | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib | reads: R1.3-001, phase-ends/phase-1.2/tasks/T3.md | done-when: i test provano che, dopo aver chiuso e riaperto l'elenco di un episodio, scegliere un'altra versione tiene l'id dell'episodio in `active_playback_item_id`, e che "Aggiorna" chiede di nuovo al server le versioni di quell'episodio invece di rileggere la memoria
  note: causa e punti di modifica già noti: adatta a DeepSeek.
  `open_and_play` usa `versions_item_id`. "Aggiorna" toglie la voce da `streams_cache` e ricarica con `versions_item_id`, `versions_media_type`, titolo e anno della finestra.
  Con l'avvio automatico acceso, `load_streams` chiuderebbe l'elenco e farebbe partire un video: "Aggiorna" lascia l'elenco aperto e non avvia nulla. Un test anche per questo. Modello: `test_episode_picked_after_reopening_the_list_is_remembered_for_the_episode` (`:7974`).
- T3 | done | title: Testo degli errori: messaggi del server in italiano, senza indirizzi né password | coder: opencode-go/deepseek | deps: T2 | files: src/aiostreams.rs, tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R1.3-002 | done-when: i test provano che server spento, codice 500, accesso rifiutato e risposta illeggibile danno ciascuno un messaggio in italiano, e che nessuno contiene l'indirizzo, l'uuid o la password
  note: traduzione di testi in un solo file, provata da test: adatta a DeepSeek.
  Vale per profili, manifest, cataloghi, ricerca, Continua a guardare, stagioni, episodi, versioni e azioni; anche i testi `failed to parse ...` e `failed to fetch fallback profile ...`. I numeri 401 e 500 restano nel testo: `tests/aiostreams_mock_test.rs:119-122` e `tests/challenger_regression_test.rs:97-102` li cercano. Non toccare `fetch_tmdb_credentials`. Il testo di `ureq` non si copia: può contenere l'indirizzo.
- T4 | done | title: Scheda e versioni: mostrare l'errore quando stagioni, episodi o versioni non arrivano | coder: opencode-go/deepseek | deps: T3 | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib | reads: R1.3-002 | done-when: per stagioni, episodi e versioni un test manda un errore e legge il messaggio sullo schermo, un altro manda una lista vuota e legge ancora il testo "Nessun ..." di oggi, e riprovando con successo il messaggio sparisce
  note: tre casi uguali con lo stesso schema di test: adatta a DeepSeek.
  Cambiando stagione gli episodi vecchi restano visibili finché arrivano i nuovi: se la nuova stagione fallisce vanno tolti, altrimenti si leggono sotto il nome sbagliato. L'errore di una stagione non scelta non si mostra.
  Le versioni non scrivono più in `error_text`: oggi quel testo ricomparirebbe nella schermata di accesso. Niente id del titolo nel messaggio. `fail_smoke` resta.
- T5 | done | title: Cataloghi: dire quali non si sono caricati, anche per Continua a guardare | coder: opencode-go/deepseek | deps: T4 | files: src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test --lib | reads: R1.3-002 | done-when: i test provano che nella Home un catalogo fallito mostra il suo nome e il motivo mentre gli altri restano visibili, che Film e Serie non dicono "Nessun ... disponibile" se la causa è un errore, e che un errore di Continua a guardare si vede nella Home
  note: stesso schema di T4 in un'altra schermata: adatta a DeepSeek.
  Se falliscono tutti i cataloghi per lo stesso motivo, un solo messaggio e non sei uguali. Gli errori si cancellano in `connect`; quello di Continua a guardare anche al cambio di profilo e quando la riga si ricarica. Se Continua a guardare fallisce ma ci sono schede vecchie, le schede restano.
- T6 | done | title: Azioni sui titoli: avvisare quando preferito, visto, voto o rimozione falliscono | coder: opencode-go/deepseek | deps: T5 | files: src/ui.rs, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R1.3-002 | done-when: per ognuna delle quattro azioni un test prova che un errore fa comparire un avviso in italiano che poi sparisce da solo, che dopo una rimozione fallita la scheda torna al suo posto con la barra di avanzamento, e che senza errori non compare nulla; `cargo test` completo è verde
  note: un messaggio nuovo e un riquadro semplice, comportamento deciso qui: adatta a DeepSeek.
  La rimozione resta immediata; prima di togliere la scheda si conservano posizione e contenuto. Il cambio di profilo non cambia `generation`: la scheda si rimette solo se il profilo è ancora lo stesso.
  L'avviso sta sopra le finestre aperte, non blocca i clic e usa `request_repaint_after` per sparire. Aggiornare in HOW_WE_WORK.md i numeri dei test (oggi 77 in tutto, 50 con `--lib`) con quelli contati.
- T7 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/1.3/ | coder: none | deps: T6 | done-when: ciò che serve ancora al progetto da .run/1.3/ è al suo posto nel repo e un'ultima esecuzione di `cargo test` è verde
  Nessuna ricerca copre questo task: è il controllo di chiusura. Non cancellare `target/`.
- T8 | done | pa-expert | coder: opencode-go/deepseek | title: Lingue preferite: riconoscere le tracce con codice a tre lettere (svedese, danese, finlandese, norvegese, greco, ebraico, ucraino, ceco, rumeno, ungherese) | files: src/aiostreams.rs | done-when: un test prova che per ognuna delle dieci lingue normalize_lang_code riconosce i codici a tre lettere (anche le varianti ISO 639-2 B e T) e il codice a due lettere dell'opzione, per audio e sottotitoli; cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —

## Risks

- I test mandano errori finti alle schermate: il comportamento con il server vero e il Wi-Fi spento si vede solo al milestone. Se l'app si avvia già senza rete si torna alla schermata di accesso con il messaggio: è il comportamento di oggi e non cambia.
- Un server che non risponde affatto può far aspettare fino a 4 secondi per la connessione e 8 per la risposta (`src/aiostreams.rs:315-317`) prima del messaggio; Jellyfin può fare più richieste di fila.
- La versione dichiarata al server passa da 0.3.0 a quella vera. `DeviceId` non cambia, quindi non ci si aspetta un nuovo accesso; da guardare al milestone.
- Restano fuori, noti: su un indirizzo Stremio (senza `/jellyfin`) le azioni del menu non fanno nulla e rispondono "riuscito"; l'errore nell'invio della posizione a fine video resta silenzioso; `status_text` continua a non essere mostrato.
- Le righe di `src/ui.rs` si spostano dopo ogni task: cercare per nome di funzione, non per numero.

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-29 router: T2 next -> done
- 2026-12-29 router: T3 next -> done
- 2026-12-29 router: T4 next -> done
- 2026-12-29 router: T5 next -> done
- 2026-12-29 router: T6 next -> done
- 2026-12-29 router: T7 next -> done
- 2026-12-29 planner: added T8 — Lingue preferite: riconoscere le tracce con codice a tre lettere (svedese, danese, finlandese, norvegese, greco, ebraico, ucraino, ceco, rumeno, ungherese)
- 2026-12-29 router: T8 next -> done
