# Phase 2.5 — Stile ovunque: portare ogni altra schermata allo stile della nuova Home, impostazioni a tutta finestra        (implements GENERATION_PLAN.md phase 2.5)
Milestone: girando per tutta l'app non si trova più nessuna schermata, finestra o pulsante con la grafica vecchia, e le impostazioni usano tutta la finestra senza tagliare l'elenco; lo sviluppatore lo controlla con l'exe di prova sulla propria istanza
Approved: 2026-12-30   Planner: claude-sonnet-5-6/medium   Plan-hash: 5a8503482f6fcefa26eee61122b145e46fba6adce71ddce4817ab23369cf2d9c

## Context

Situazione letta nel repo il 2026-12-30 (commit `f44056f`).

**Lo stile è già deciso.** È quello della Home approvata nella 2.4 ("Sì, con il rosso (consigliato)", R74): valori in `src/theme.rs`, componenti in `src/widgets*`. Non si propongono varianti. Le immagini approvate si rifanno con C0042.
- Che cosa non gli piace: fondi marroni, oro, titoli con grazie, riquadri. Li legge come design da IA (R51).
- Regole prese dalla Home, valide per ogni schermata:
  - Fondo `BG`, finestre e superfici `SURFACE`, al passaggio del mouse `SURFACE_HOVER`. Nessun bordo a riposo: né righe, né schede, né finestre.
  - Il rosso `ACCENT` solo su barre di avanzamento, barra del video compresa, e sul segnale di aggiornamento. Il pulsante principale è bianco (`primary_button`), gli altri `secondary_button`. La voce attiva si riconosce da fondo e luminosità, non dal rosso.
  - Quattro misure di testo (44, 20, 15, 13), più quelle già in `theme.rs`; il peso vero viene da `semi_family` e `bold_family`: `.strong()` in egui cambia solo il colore.
  - Raggi: 8 per schede, immagini e pulsanti, 12 per le finestre, 4 per i controlli piccoli.
- Se a una schermata serve un valore che manca, si aggiunge a `theme.rs` con un nome. Mai un numero di colore altrove.

**Che cosa è già nuovo** (2.4): barra in alto, banner, "Continua a guardare", righe, scheda del poster in tutte le pagine, avvisi, fascia dell'aggiornamento, icone di chiusura.

**Che cosa è vecchio**, tutto in `src/ui.rs` (19.682 righe, circa 7.480 prima dei test), tranne la schermata di avvio in `src/start_screen.rs`:
- impostazioni, accesso, profili, tendina del profilo;
- scheda del titolo, finestra delle versioni, cornice del catalogo aperto;
- titoli e messaggi di Film, Serie e ricerca;
- comandi del player, il suo riquadro di errore, la schermata di avvio;
- menu col tasto destro: prende i colori dal tema, ma le voci sono pulsanti di egui.

**Vincoli**
- L1 e `docs/PRE_PA3_STATE.md`, "Decided, not to be undone": cambia l'aspetto, non i meccanismi. In particolare: velo sotto la finestra (`Middle` < `Foreground`), nessuna chiamata sincrona a mpv, controllo aggiornamenti ogni 90 secondi, distinzione tra dato letto e dato dedotto nei badge.
- I badge si ridisegnano nella 2.6 (R38, R62). Qui passano i colori in `theme.rs` e prendono angoli smussati e nessun bordo; restano verde e giallo, e gli stessi testi.
- Nessuna opzione, pulsante, testo o dato nuovo. `examples/pages_preview.rs` di Antigravity ha dati e controlli inventati e non compila col repo di oggi: si guardano solo le misure elencate in R2.5-002, il codice non si copia (R59).
- Una schermata esce da `src/ui.rs` solo se questa fase la rifà. Va in un modulo figlio, `src/ui/<nome>_view.rs`: un figlio vede i campi privati di `StreamFastApp`, un file accanto come `src/home_view.rs` no.
- L2: niente segreti né indirizzo dell'istanza in log, errori, test, immagini, commit. Agenti e test mai sull'istanza reale: solo server finti. L'app si avvia con `LOCALAPPDATA` e `APPDATA` su una cartella di prova e la vera cartella `StreamFast` nel PATH.
- Le immagini delle schermate non entrano nel repo: stanno in `.run/2.5/`. La cartella `StreamFast-antigravity` non si tocca.
- Nessuna pubblicazione tra 2.4 e 2.5 (R37): niente numero di versione, `RELEASE_NOTES.md` o tag. `target/trial/`, `target/trial-2.3/`, `target/trial-2.4/` restano; niente `cargo clean`.
- Coder: solo `opencode-go/deepseek` (R1), 2 nuovi tentativi dopo aver corretto il brief, poi `blocked`. L'aspetto lo decide l'esperto e lo scrive nel brief in numeri e nomi di `theme.rs`.
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash. Oggi `cargo test` passa con 605 test. Chi ne aggiunge aggiorna i numeri in `HOW_WE_WORK.md`.
- Da non riaprire: lo sviluppatore non ha ancora riferito l'esito delle sei prove della 2.4 e l'istanza vera non è provata. Nessun task lo sostituisce.

## Rationale

- **Prima le schermate di oggi (T1).** Lo scope chiede l'elenco con immagine prima e dopo. Nella 2.4 ogni task ha riscritto a mano codice temporaneo per fotografare l'app (C0024, C0038). Qui servono circa 25 scene due volte, e le fasi 2.6-2.8 cambieranno le stesse schermate. Quindi una modalità che le fotografa tutte, dietro la feature di Cargo `screens`, spenta di norma: non entra negli exe e non aggiunge librerie. Alternativa scartata: codice temporaneo in ogni task, più lento e mai uguale a sé stesso.
- **Poi i componenti che mancano (T2)**, così nessuna schermata si disegna i suoi. Casella, tendina, cursore, campo e voce di menu restano quelli di egui sotto, con l'aspetto deciso in un solo punto: riscriverli da zero toglierebbe tastiera e comportamenti già provati.
- **Impostazioni per prime tra le schermate (T3)**: sono la richiesta esplicita (I9) e usano tutti i controlli nuovi.
- **Le impostazioni restano disegnate sopra la pagina**, in un'area opaca grande come la finestra, senza velo. Sostituire la pagina fermerebbe il caricamento dei cataloghi, che oggi parte da `render_browse`, e cambierebbe le regole di Esc delle altre finestre. A vista non c'è differenza.
- **Player per ultimo tra le schermate (T8) e senza spostarlo di file**: cambiano solo le chiamate di disegno, così il diff mostra che tasti, avanzamento e regole di mpv non sono toccati.
- **Il controllo cresce con la fase.** In T2 nasce con `src/ui.rs` e `src/start_screen.rs` come unici file ancora vecchi; i file nuovi sono controllati dal primo giorno; T9 toglie le eccezioni. Metterlo solo alla fine farebbe scoprire tutto insieme.
- **Una sola sosta (T10)**, quando tutto è fatto: lo stile è già approvato, e guardare l'intera app una volta gli costa meno che giudicare una schermata alla volta. Il rischio è correggere tardi, ma i valori stanno in un posto solo. Le correzioni sono in T11.

## Interfaces

Da R2.5-001, R2.5-002, R2.5-003, R2.5-004, con i punti principali riletti nel codice. Righe a `f44056f`: dopo i primi task si spostano, cercare per nome.

**Stile e componenti già pronti**
- `src/theme.rs`: colori `:6-34`, raggi `:49-55`, spazi e misure `:58-133`; `is_compact(width: f32) -> bool` `:136`, `page_padding(width: f32) -> f32` `:141`, `semi_family(ctx) -> FontFamily` `:199`, `bold_family(ctx) -> FontFamily` `:204`, `apply_theme(ctx: &egui::Context)` `:210` (aspetto di tutti i controlli standard di egui).
- `plain_icon_button(ui: &mut egui::Ui, icon: Icon, icon_size: f32, tooltip: &str) -> Response` `src/widgets/buttons.rs:9`; `primary_button(ui, label: &str, icon: Option<Icon>) -> Response` `:102`; `secondary_button(ui, label: &str, icon: Option<Icon>) -> Response` `:107`.
- `window_frame<R>(ui: &mut egui::Ui, title: &str, width: f32, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> WindowFrame<R>` `src/widgets/window.rs:24`, `WindowFrame { inner: R, rect: Rect, closed: bool }` `:12`. Disegna solo cornice, titolo e chiusura: velo, Esc e scorrimento restano a chi la chiama.
- `search_field(ui: &mut egui::Ui, id_salt: &str, text: &mut String, hint: &str, width: f32) -> Response` `src/widgets/field.rs:11`; `notice(ui: &mut egui::Ui, kind: NoticeKind, text: &str, max_width: f32) -> NoticeResponse` `src/widgets/notice.rs:29`; `section_header(ui: &mut egui::Ui, title: &str)` `src/widgets/rows.rs:10`.
- `enum Icon { Play, Close, ChevronLeft, ChevronRight, Info, Alert, Search, Settings, User }` `src/widgets/icons.rs:4`; `draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32)` `:18`.
- `cover_uv(tex_size: Vec2, rect_size: Vec2, align_y: f32) -> Rect` `src/widgets/paint.rs:63`; `paint_texture_cover(painter, rect: Rect, tex: &TextureHandle, rounding: f32, align_y: f32)` `:82`; `paint_vertical_gradient` `:8`.
- `hero_facts(ui, facts: &[&str])` `src/widgets/hero.rs:174`, `hero_overview(ui, text: &str, max_rows: usize)` `:201`.
- `pub(crate) fn draw_poster_grid(ui: &mut egui::Ui, items: &[CatalogItem], images: &mut ImageShelf, pad: f32) -> Option<String>` `src/home_view.rs:474`; `pub(crate) fn draw_poster_card(ui, item: &CatalogItem, images: &mut ImageShelf, view_priority: Priority, near: Rect, size: Vec2) -> bool` `:320`.
- Mancano: casella, tendina, cursore, campo con etichetta e password, voce di barra laterale, riga di elenco cliccabile, voce di menu, etichetta, riga "rotella e testo", icone Pausa, Volume, Muto, Schermo intero, Indietro, freccia in giù e in su, barra del video.

**`src/ui.rs`, schermate**
- Costanti vecchie `:57-71`: `BG_HERO`, `BG_SURFACE`, `BG_CARD`, `BG_CARD_HOVER`, `BORDER_SUBTLE`, `ACCENT_RED`, `TEXT_PRIMARY`, `TEXT_MUTED`, `PLACEHOLDER_COLOR`, `ROUND_SM`, `ROUND_LG`, `SCRIM_COLOR`.
- `fn draw_frame(&mut self, ctx: &egui::Context)` `:6318`: schermata di avvio; poi player, oppure barra e pagina (`View::Login`, `Profiles`, `Browse`); poi catalogo, scheda, versioni, impostazioni in quest'ordine `:6400-6403`; poi avvisi.
- `fn render_settings_modal(&mut self, ctx: &egui::Context)` `:2751`; `fn render_settings_tab_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, changed: &mut bool, close: &mut bool)` `:2923`. Aree `settings_modal_scrim` e `settings_modal`; sezioni 0-7 in `settings_tab`, numeri usati anche dai test; id `pref_audio_lang`, `pref_sub_lang`, `top10_mode_combo`. Tutto ciò che contengono è elencato in R2.5-004, sezione 1.
- `fn render_profiles(&mut self, ui: &mut egui::Ui, ctx: &egui::Context)` `:3206`; `fn render_login(&mut self, ui: &mut egui::Ui, ctx: &egui::Context)` `:3331`; tendina "Profilo" in `render_top_bar` `:2642-2748`; fascia dell'aggiornamento `:2596-2625`.
- `fn render_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context)` `:3602`: vecchi solo titoli e messaggi `:3643-3676`, `:3762-3774`, `:3886-3900`, `:3998-4057`. La logica dei cataloghi tra un disegno e l'altro non si tocca.
- `fn render_catalog_modal(&mut self, ctx: &egui::Context)` `:4116`; `fn render_detail_modal(&mut self, ctx: &egui::Context)` `:4215`; `fn render_versions_modal(&mut self, ctx: &egui::Context)` `:5023`.
- `fn draw_aiostreams_badges_with_pref(..)` `:6994`; `fn badge(ui: &mut egui::Ui, label: &str, bg: Color32)` `:7325`.
- `pub(crate) fn show_item_menu(resp: &egui::Response, item: &CatalogItem)` `:6643`, chiamata da `src/home_view.rs:354` e `:723`; `fn draw_load_error(ui: &mut egui::Ui, text: &str)` `:6545`; `fn show_notice(ctx, kind: NoticeKind, text: &str, until: Instant) -> bool` `:6526`.
- `fn render_player(&mut self, ctx: &egui::Context, status: &PlayerStatus)` `:5416`: tasti `:5430-5488`, comparsa dei comandi `:5489-5496`, immagine `:5508-5534`, errore e caricamento `:5535-5632`, comandi `:5635-6038`. Id `player_seek_bar`, `player_sub_lang`, `player_audio_lang`. Icone private `draw_icon_back`, `_play`, `_pause`, `_volume`, `_fullscreen` `:7396-7468`.
- `pub fn draw(ui: &mut egui::Ui, title: &str, picture: Option<&TextureHandle>) -> bool` `src/start_screen.rs:70`.

**Cause trovate leggendo, da confermare con una prova prima di correggere**
- Elenco delle impostazioni tagliato: dentro `ui.horizontal` la colonna di destra prende l'altezza della barra laterale (`:2791`, `:2859`), quindi l'elenco che scorre si ferma dove finisce la barra. Nella schermata dello sviluppatore (`docs/feedback-gen2/impostazioni.png`) il taglio è proprio lì.
- Barra di scorrimento sull'ultima colonna del catalogo aperto: le righe della griglia non contano il margine destro (`src/home_view.rs:497-505`) e l'area che scorre si stringe al contenuto (`:4194`, nessun `auto_shrink`). `auto_shrink([false, true])` dovrebbe portarla al bordo della finestra.

**Controlli sui file di codice**
- `hand_written_colours(source)` `src/widgets/tests.rs:810` e `test_no_colour_is_written_by_hand_in_widgets` `:837`: solo `src/widgets*`.
- `test_no_character_used_as_icon_in_ui_and_home_view` `src/ui/tests/close_icons.rs:268`: solo `src/ui.rs` (fino a `mod tests {`) e `src/home_view.rs`. Le schermate che escono da `src/ui.rs` vanno aggiunte.

**Avvio e immagini**
- `src/main.rs:13-15`: `--smoke-test`, `--mock-demo`, `--mock-demo-jellyfin`; finestra 1240x760, minimo 900x560. `fixtures::encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8>` `src/fixtures.rs:41`.

## Cookbook

- C0024, C0038: fotografare l'app dall'interno, scene, mouse e scorrimento finti (T1, T10).
- C0034, C0033: componenti disegnati a mano, testo che va a capo per un pelo, angoli e sfumature (T2, T4, T8).
- C0036: riquadri cliccabili sopra la finestra delle versioni, rotella nelle immagini (T5, T7).
- C0016: niente disegnato fuori dai bordi di una finestra che scorre (T3, T4, T5, T6).
- C0003: elenco che si apre su una riga precisa (T5). C0002: elenco ancora in caricamento (T5). C0006: scheda di una serie, errori e nuovi tentativi (T4).
- C0028: tutti i casi del logo nella scheda (T4). C0037, C0014: testo ai margini, pagina ferma quando qualcosa sopra cambia altezza (T6).
- C0008: menu e avvisi (T6, T7). C0017: schermata di avvio (T8). C0001: player senza libmpv (T8).
- C0041, C0042: confronto con la Home approvata (T10, T11). C0032: exe di prova (T11).

## Research

- R2.5-001: scheda, versioni, catalogo aperto, pagine: parti, misure, id, testi, test. T4, T5, T6.
- R2.5-002: controlli sui file di codice e misure utili dell'anteprima di Antigravity. T2, T3, T9.
- R2.5-003: comandi del player e regole da non toccare. T8. Vale la sezione finale "Corrections" dove contraddice il resto.
- R2.5-004: impostazioni, accesso, profili, tendina, avvisi, menu, con i test. T3, T6, T7. La sua proposta di sostituire la pagina non si segue (`## Rationale`).
- R0-003 (`phase-ends/phase-2.1/research/R0-003.md`): inventario dell'interfaccia fatto per la generazione. Di sfondo: è precedente alla 2.4 e nessun task ne dipende.

## Developer decides

- Bip dei test (aperta, R78): in questa fase i test girano decine di volte e si sentono i bip dei video di prova. Consiglio: sì a un piccolo lavoro che li rende muti solo nei test (`tests/mpv_live_stress_test.rs`), senza toccare il volume dell'app. Non è nel piano: se dice sì, si aggiunge come primo task.

## Triage

- P2.4-1: postpone: 2.9 -- può provarlo solo lo sviluppatore sull'istanza vera; è già il punto 5 delle prove della 2.4 che ha in mano, e la 2.9 è la fase della prova reale. Lo stile non lo tocca.

## Tasks

- T1 | done | title: Album delle schermate: fotografare da sola ogni schermata dell'app, prima di cambiarla | coder: opencode-go/deepseek | files: Cargo.toml, src/main.rs, src/ui.rs, src/ui/screens.rs, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-001, R2.5-003, R2.5-004 | done-when: un solo comando, con la feature `screens`, scrive un PNG per ogni scena dell'elenco qui sotto a 1240x760 e a 900x560; le immagini di oggi sono in `.run/2.5/prima/` e l'esperto le ha guardate; senza la feature l'app è identica a prima e nessuna libreria è aggiunta; il comando è in `HOW_WE_WORK.md`
  Scene: accesso, accesso con errore, profili, tendina del profilo, Home, Film, Serie, pagina in caricamento, pagina con errore, ricerca con risultati e senza, catalogo aperto, menu col tasto destro, scheda di un film, scheda di una serie con più di 10 episodi (in alto e scorsa), versioni piene, in caricamento e vuote, le otto sezioni delle impostazioni con Esplorazione su "Manuale", avviso normale e di errore, fascia dell'aggiornamento, schermata di avvio, player con comandi visibili, tendina Audio del player aperta, errore del player.
  Solo server finti e dati finti; nessuna scena scarica un aggiornamento o chiama `config::load_config`, `save_config` o `clear_config`. L'app parte con `APPDATA` e `LOCALAPPDATA` su `.run/2.5/`.
  Le immagini "prima" si rifanno in ogni momento da un `git archive` del commit di questo task: scriverlo nel riassunto. Coder: esterno, tecnica già scritta in C0024 e C0038.
- T13 | done | pa-expert | coder: opencode-go/deepseek | title: Prove mute: i test del player non fanno più sentire bip | files: tests/mpv_live_stress_test.rs, src/player/mpv.rs | done-when: cargo test non produce alcun suono (i test del player che riproducono i file con i bip girano muti), senza cambiare il volume né il comportamento dell'app e senza saltare o indebolire test, cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T2 | done | title: Controlli comuni: creare caselle, tendine, campi, righe, voci di menu ed etichette nello stile approvato | coder: opencode-go/deepseek | deps: T1 | files: src/theme.rs, src/widgets.rs, src/widgets/, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-002, R2.5-004, phase-ends/phase-2.4/tasks/T2.md, phase-ends/phase-2.4/tasks/T3.md | done-when: esistono, con i soli valori di `theme.rs`, i componenti che mancano elencati in `## Interfaces` tranne icone e barra del player; ognuno ha un test di misura, clic e stato spento, e quelli che si usano da tastiera un test con la tastiera; un test unico cerca in tutto `src/` colori, angoli, misure di testo e controlli di egui scritti fuori da `theme.rs` e `widgets*`, con `src/ui.rs` e `src/start_screen.rs` come sole eccezioni dichiarate
  Casella, tendina, cursore e campo restano quelli di egui, avvolti in una funzione. La tendina mostra tutte le voci o scorre, e non esce mai dalla finestra, neanche a 900x560. Accesi e scelti in chiaro (`BUTTON_LIGHT`, `SELECTION`), non in rosso.
  Il test trova anche le chiamate spezzate su più righe (`ui` a capo `.button(`), si ferma al codice di prova di ogni file e prova sé stesso su frasi giuste e sbagliate. Fuori dal divieto: `Color32` come tipo, `theme::IMAGE_TINT` per le immagini.
  I test nuovi vanno in file nuovi: `src/widgets/tests.rs` è già di 2.500 righe.
- T3 | done | title: Impostazioni a tutta finestra: stessa barra laterale di oggi, elenchi interi che scorrono, controlli nuovi | coder: opencode-go/deepseek | deps: T2 | files: src/ui.rs, src/ui/settings_view.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-004, R2.5-002, T2 | done-when: le impostazioni coprono tutta la finestra a 900x560, 1240x760 e 1920x1080; con 36 cataloghi e "Manuale" l'ultimo catalogo si raggiunge scorrendo e si può spuntare, con un test che prima della correzione falliva; le otto sezioni hanno le stesse voci, gli stessi testi e gli stessi effetti di oggi, nessuna in più; Esc e la chiusura riportano dove si era
  Forma: titolo "Impostazioni" e chiusura in alto; a sinistra i tre gruppi e le otto voci di oggi, circa 220 di larghezza (160 sotto 980); a destra la sezione, con il testo largo al massimo circa 720 e il controllo di ogni opzione sulla sua riga. Barra e contenuto scorrono ognuno per conto suo.
  Area opaca sopra la pagina, non al suo posto (`## Rationale`): i cataloghi continuano a caricarsi e nessun'altra finestra deve comparire sopra.
  Con una tendina aperta, il primo Esc chiude la tendina, non le impostazioni: verificare com'è oggi e lasciarlo scritto se cambia.
  "Disconnetti" conserva il controllo `AppMode::Normal`: senza, una demo cancellerebbe la configurazione vera. I test non chiamano mai `clear_config`. Restano `show_settings_modal`, `settings_tab` e i numeri 0-7, usati da circa 20 punti dei test. Il commento `DISABLED` sulle etichette dei poster si porta con sé (serve alla 2.7).
- T4 | done | title: Scheda del titolo: rifare testata, trama, stagioni, episodi e titoli simili nello stile della Home | coder: opencode-go/deepseek | deps: T3 | files: src/ui.rs, src/ui/detail_view.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-001, T2, phase-ends/phase-2.4/tasks/T6.md, phase-ends/phase-2.4/tasks/T7.md | done-when: la scheda di film e serie usa solo componenti e valori comuni, con angoli smussati anche sull'immagine in testa e su quelle degli episodi, e nessun bordo a riposo; "Riproduci", scelta della stagione, clic sull'episodio, "mostra altri", titoli simili, Esc e clic fuori fanno le stesse cose di oggi; niente esce dai bordi mentre si scorre; i casi del logo di C0028 sono guardati a 1240x760 e a 900x560
  Resta una finestra, con le misure massime di oggi e raggio 12. Gli episodi sono righe senza riquadro: fondo solo al passaggio del mouse, che deve accendersi su tutta la riga (oggi l'immagine segue un calcolo diverso dalla riga).
  Le immagini si chiedono come oggi, con le stesse priorità: spostare il codice, non riscriverlo.
- T5 | done | title: Finestra delle versioni: elenco pulito senza riquadri, filtro e pulsanti nuovi, badge con angoli smussati | coder: opencode-go/deepseek | deps: T4 | files: src/ui.rs, src/ui/versions_view.rs, src/theme.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-001, T2, T4 | done-when: finestra, filtro, "Aggiorna", righe, "Copia", messaggi di caricamento, errore ed elenco vuoto usano solo componenti e valori comuni; la versione in uso e l'ultima usata si riconoscono senza bordo; i badge hanno i colori in `theme.rs`, gli stessi testi e la stessa distinzione verde e giallo; "Copia" vince sempre sulla riga, l'elenco si apre sulla versione ricordata e un avviso resta cliccabile sopra la finestra
  L'ordine dei due `interact` (prima la riga, poi "Copia") e i livelli `Tooltip` e `Debug` non cambiano. `search_field` ha la lente e il pulsante per svuotare: va bene per il filtro, con il testo di suggerimento di oggi.
  Il disegno definitivo dei badge è della 2.6: qui il minimo perché non sembrino vecchi.
- T6 | done | title: Film, Serie, ricerca e catalogo aperto: titoli, messaggi, menu col tasto destro e barra di scorrimento | coder: opencode-go/deepseek | deps: T5 | files: src/ui.rs, src/home_view.rs, src/ui/catalog_view.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-001, R2.5-004, T2, phase-ends/phase-2.4/tasks/T7.md, phase-ends/phase-2.4/tasks/T10.md | done-when: titoli di pagina, caricamento, errori ed elenchi vuoti hanno lo stesso aspetto in Home, Film, Serie, ricerca e catalogo aperto; la barra di scorrimento del catalogo aperto non tocca nessuna locandina, con un test che prima falliva; il menu col tasto destro usa la voce di menu comune e ha le stesse voci; Film e Serie arrivano ancora all'ultimo titolo
  Testi identici: i test li cercano. La logica che chiede e ritenta i cataloghi (`:3933-3997`, `:4063-4093`) non si tocca, e un messaggio che cambia altezza non deve spostare la pagina (C0014). Restano in `src/ui.rs` le pagine; esce solo il catalogo aperto.
- T7 | done | title: Accesso, profili e tendina del profilo: portarli allo stile nuovo con le stesse funzioni | coder: opencode-go/deepseek | deps: T6 | files: src/ui.rs, src/ui/login_view.rs, src/ui/profiles_view.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-004, T2 | done-when: accesso, scelta del profilo e tendina usano solo componenti e valori comuni; istanza rapida, indirizzo, UUID, password nascosta, Invio, "Connetti", "Demo Mock", errore e rotella funzionano come oggi; a 900x560, con l'errore visibile, "Connetti" si vede e si clicca; un test disegna accesso e profili, che oggi non ne hanno; fascia dell'aggiornamento e avvisi sono ricontrollati accanto al resto
  Accesso senza riquadro: colonna di 440 sul fondo della pagina, marchio come nella barra in alto. Profili: immagini smussate, bordo solo al passaggio del mouse o con la tastiera, nome sotto. La tendina è una superficie `SURFACE` con le voci di menu comuni, e il profilo attivo segnato.
  "Disconnetti / Cambia istanza" conserva tutti i passaggi di oggi, controllo `AppMode::Normal` compreso.
- T8 | done | title: Comandi del player: cambiare solo l'aspetto di icone, barra, tendine, errore e schermata di avvio | coder: opencode-go/deepseek | deps: T7 | files: src/ui.rs, src/start_screen.rs, src/widgets/icons.rs, src/widgets/, src/theme.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-003, T2, phase-ends/phase-2.2/tasks/T1.md | done-when: ogni comando del player è disegnato con icone e componenti comuni e fa la stessa cosa di oggi con lo stesso clic, trascinamento e tasto; un test clicca ogni comando e controlla la chiamata al player finto; i comandi spariscono dopo 3 secondi come oggi; a 900x560 con titolo lungo nulla si sovrappone; l'esperto ha guardato i comandi sopra un video vero della demo, con libmpv; il diff non cambia una riga di tasti, avanzamento, ripresa o ordine di disegno
  Prima il test dei comandi, verde sul codice di oggi, poi l'aspetto. Icone nuove in `Icon`: Pausa, Volume, Muto, Schermo intero, Indietro; le cinque funzioni private spariscono. "-10s" e "+10s" restano scritte.
  Barra del video: rosso `ACCENT` su `BAR_TRACK`, estremi arrotondati, stesso id e stessa zona cliccabile. Volume in chiaro. Tempo rimasto con cifre che non ballano.
  Il video è disegnato prima e i comandi dopo, nello stesso pannello: nessun fondo pieno sopra il video. Il nero dietro il video entra in `theme.rs` con un nome.
  Il file resta `src/ui.rs`: niente spostamenti (`## Rationale`).
- T9 | done | title: Controllo finale dello stile: nessun colore, angolo o pulsante fuori dai componenti comuni | coder: opencode-go/deepseek | deps: T8 | files: src/, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.5-002, T2, T8 | done-when: il test di T2 passa su tutto `src/` senza file esclusi, e ogni riga ammessa ha il motivo scritto accanto; le vecchie costanti di `src/ui.rs` e le funzioni rimaste senza uso non esistono più; il controllo dei caratteri usati come icone copre anche i file nuovi; un colore, un angolo e un pulsante messi apposta in un file fanno fallire il test
  Se una riga ha bisogno di un'eccezione, prima si prova a darle un nome in `theme.rs`.
- T17 | done   | pa-expert | coder: opencode-go/deepseek | title: Ricerca istantanea sui cataloghi: risultati a ogni lettera, senza schermata di attesa | files: — | done-when: a ogni lettera i risultati presi dall'indice locale dei titoli compaiono nello stesso fotogramma, prima quelli che iniziano con il testo scritto e poi quelli che lo contengono. Le risposte dell'istanza si aggiungono quando arrivano senza mai svuotare la pagina. L'indice dei titoli è salvato sul PC e vale già alla riapertura, separato per profilo, senza token. Le ricerche già fatte ricompaiono subito. cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T16 | done   | pa-expert | coder: opencode-go/deepseek | title: Avvio istantaneo: profili e Home subito da ciò che è salvato sul PC, poi aggiornati | files: — | done-when: i tempi di avvio sono misurati prima e dopo con il server finto. Alla riapertura la scelta del profilo e la Home del profilo, con righe e locandine, compaiono subito dai dati salvati senza aspettare la rete e si aggiornano in sottofondo senza saltare sotto il mouse. Ogni profilo vede solo i propri dati. Dati mancanti o rovinati si ricadono nel caricamento normale. Token, password, chiave TMDB e indirizzi di flusso non finiscono su disco. cargo test verde, nessuna dipendenza nuova | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T15 | done   | pa-expert | coder: opencode-go/deepseek | title: Scheda delle serie: aprirsi sulla stagione e sull'episodio a cui si è arrivati, con gli episodi subito | files: — | done-when: aprendo una serie già iniziata, anche dal poster, la scheda mostra la stagione giusta con l'episodio da riprendere evidenziato (o il successivo se quello è finito), le altre stagioni restano a un clic e una scelta fatta a mano non viene sovrascritta da risposte in ritardo. Una serie mai vista si apre sulla prima stagione. Gli episodi già visti una volta compaiono subito da ciò che è salvato e si aggiornano in sottofondo. cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T14 | done   | pa-expert | coder: opencode-go/deepseek | title: Flussi pronti dalla scheda: versioni cercate e primo flusso preparato prima di premere Riproduci | files: — | done-when: prima di scrivere codice sono verificati sulle fonti ufficiali i limiti di chiamate di TorBox e di AIOStreams e che cosa conta come uso preparando un flusso, e la scelta di quanti flussi preparare (uno o due) è scritta nel riepilogo con il motivo. Aprendo la scheda di un film, o di una serie sull'episodio a cui si è arrivati, le versioni si chiedono subito e il primo flusso (il secondo solo se i limiti lo consentono) è preparato senza scaricare il video. Verso la fine di un episodio si prepara allo stesso modo il successivo. Scorrendo o aprendo tante schede di seguito le richieste vecchie si annullano e non si superano i limiti. Si può spegnere dalle Impostazioni. Nessun indirizzo di flusso o token finisce su disco o nei registri. cargo test verde con server finti, nessuna dipendenza nuova | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T10 | done | title: Confronto prima e dopo: guardare ogni schermata e mostrarle allo sviluppatore | coder: opencode-go/deepseek | deps: T9 | files: src/ui/, src/widgets/, src/theme.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T1, T9, phase-ends/phase-2.4/tasks/T8.md | review: yes | done-when: per ogni scena di T1, alle due misure, c'è un'immagine unica con prima e dopo affiancati in `.run/2.5/confronto/`, e il riassunto ne ha l'elenco; l'esperto le ha guardate tutte e ha corretto ciò che stona; la Home è uguale a quella approvata; lo sviluppatore le ha viste e ha risposto
  Se `.run/2.5/prima/` manca, si rifà come scritto nel riassunto di T1.
  Che cosa cercare: bordi a riposo, bluastri rimasti, testi di misura diversa per la stessa cosa, titoli in peso normale, margini diversi tra pagine, testo tagliato a 900x560.
  Allo sviluppatore: una pagina di italiano semplice, prima impostazioni, scheda, versioni e player, poi il resto. Una domanda sola: che cosa stona? Consiglio: approvare, e lasciare i badge alla 2.6.
- T11 | done | title: Correzioni e prova completa: applicare le sue osservazioni, misurare e preparare l'exe | coder: opencode-go/deepseek | deps: T10 | files: src/, README.md, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T10, phase-ends/phase-2.4/tasks/T8.md | done-when: ogni osservazione di T10 è applicata, o c'è scritto perché no, con l'immagine rifatta; `cargo test` è verde e `--smoke-test` passa sull'exe `target/trial-2.5/release/streamfast.exe`; `speed_home_frame` e `speed_film_scroll` non sono peggiori di prima della fase; il riassunto ha l'elenco breve delle prove per lo sviluppatore
  Le misure si confrontano con il codice di `f44056f`, alternando le due versioni.
  Prove per lui, in italiano semplice, con l'exe a percorso intero: giro di tutte le schermate, impostazioni con l'elenco dei cataloghi fino in fondo, scheda di un film e di una serie, versioni, un video con ogni comando, cambio profilo. "Disconnetti" solo se vuole rifare l'accesso. Questo exe prende il posto di quello della 2.4.
- T12 | done | title: Phase cleanup: move what the repo still needs out of .run/2.5/ | coder: none | deps: T11 | done-when: ciò che serve ancora da `.run/2.5/` è al suo posto nel repo; nessuna immagine delle schermate è seguita da git; le tecniche nuove sono nel cookbook; `assets/libmpv-2.dll` non c'è; le cartelle `target/trial*` sono intatte
- T18 | done | pa-expert | coder: opencode-go/deepseek | title: Misure adattate allo schermo: locandine più grandi e schede di film e serie che crescono con la finestra | files: — | done-when: Le locandine di Home, Film, Serie, ricerca e catalogo aperto sono di nuovo almeno grandi come nella 1.3.0 (212x312, oggi 188x282) e crescono con la finestra, così su uno schermo 2560x1440 ce ne sono meno e più grandi. La scheda di film e serie cresce in proporzione alla finestra invece di fermarsi a 860x820. Guardate le immagini a 900x560, 1920x1080 e 2560x1440 (schermate dello sviluppatore, se presenti, in .run/2.5/feedback), con le immagini richieste nella nuova misura. cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T19 | done   | pa-expert | coder: opencode-go/deepseek | title: Correzioni dalle sue prove: menu col tasto destro, rimozioni, barra di avanzamento e rotellina nei profili | files: — | done-when: Le voci per rimuovere dai preferiti o il voto compaiono solo se il titolo è tra i preferiti o ha un voto. Ogni titolo in Continua a guardare si può rimuovere da lì col tasto destro, anche se guardato per pochi istanti. Aprendo il menu col tasto destro il titolo resta evidenziato. La barra di avanzamento compare solo sulle immagini della riga Continua a guardare, in nessun altro poster o immagine orizzontale. Nella scelta del profilo non c'è più la rotellina di caricamento accanto al pulsante delle impostazioni. Un test per ciascun punto, cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T20 | done   | pa-expert | coder: opencode-go/deepseek | title: Avvio del video: scoprire perché sull'istanza vera la preparazione dalla scheda non fa partire prima, e correggere | files: — | done-when: Lo sviluppatore ha provato il punto 8 (film aperto, 5 secondi, Riproduci) e non parte prima. Sono scritte le cause possibili con la loro prova (versione non segnata pronta, flusso che non passa dall'indirizzo di riproduzione di AIOStreams, cache dei link, tempo di apertura del video), corretto ciò che dipende dall'app, e l'exe di prova registra i tempi dei passaggi senza indirizzi, token o chiavi, per misurare sulla sua istanza. cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T22 | done   | pa-expert | coder: opencode-go/deepseek | title: Ricerca istantanea su TMDB: trovare mentre scrive anche i titoli mai visti, con filtri propri | files: — | done-when: Mentre si scrive, oltre ai risultati locali già immediati, compaiono i titoli trovati direttamente su TMDB con la chiave letta dall'istanza, senza schermata di attesa e senza spostare ciò che è già visibile, con richieste vecchie annullate, risposte tenute in memoria e locandine piccole. Prima di scrivere codice è verificato sul codice di AIOStreams che un titolo trovato su TMDB e fuori dai cataloghi si possa aprire e riprodurre (identificativi), e il riassunto dice che cosa resta da provare sulla sua istanza. Filtri accesi di partenza e spegnibili dalle Impostazioni: lingue originali escluse (come le indiane), voti e popolarità minimi, titoli non ancora usciti, e in sottofondo quelli mai usciti in Italia quando il dato esiste. Senza chiave TMDB la ricerca resta quella di oggi. Nessuna chiave o token su disco o nei registri, tempi misurati prima e dopo con un server finto, nessuna dipendenza nuova, cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T21 | done   | pa-expert | coder: opencode-go/deepseek | title: Exe di prova dopo le correzioni: compilare, provare l'avvio e preparare le prove per lo sviluppatore | files: — | done-when: cargo test verde, l'exe target/trial-2.5b/release/streamfast.exe passa --smoke-test con cartelle di appoggio vuote, le exe di prova precedenti e la cartella vera di StreamFast sono intatte, e il riassunto ha l'elenco breve in italiano delle prove sulle sole cose corrette | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T23 | done | pa-expert | coder: opencode-go/deepseek | title: Filtri della ricerca personalizzabili dalle Impostazioni: voto, numero di voti e altre scelte | files: — | done-when: In Impostazioni, Esplorazione, l'utente sceglie i valori dei filtri sui titoli trovati su TMDB invece di avere solo quattro caselle: voto medio minimo, numero minimo di voti, popolarità minima, anno di uscita da e a, lingue originali da escludere (scelte da un elenco), generi da escludere, non ancora usciti, film mai usciti in Italia. I valori di partenza danno gli stessi risultati di oggi, un pulsante li ripristina, le scelte restano alla riapertura e la ricerca le applica subito. I filtri continuano a non toccare i risultati dei suoi cataloghi. L'exe target/trial-2.5c/release/streamfast.exe passa --smoke-test con cartelle di appoggio vuote e le exe precedenti restano intatte. cargo test verde, nessuna dipendenza nuova | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —
- T24 | done   | pa-expert | coder: opencode-go/deepseek | title: Scelta della fonte di ricerca: solo TMDB, solo AIOStreams o entrambi | files: — | done-when: In Impostazioni, Esplorazione, l'utente sceglie la fonte della ricerca tra Entrambi (di partenza, come oggi), Solo TMDB e Solo AIOStreams. Con Solo AIOStreams compaiono i titoli dei suoi cataloghi e le risposte dell'istanza e TMDB non viene interrogato. Con Solo TMDB compaiono solo i titoli di TMDB, filtrati, e l'istanza non viene interrogata per la ricerca. Senza chiave TMDB la scelta lo dice e la ricerca usa AIOStreams. La scelta resta alla riapertura e la ricerca aperta si aggiorna subito. L'exe target/trial-2.5d/release/streamfast.exe passa --smoke-test con cartelle di appoggio vuote e le exe precedenti restano intatte. cargo test verde, nessuna dipendenza nuova | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: — | est-ctx: — | review: no | wait-for: —

## Risks

- **Un comando cambia comportamento senza che si veda.** Il codice si sposta mentre si ridisegna. Segnale: un test di oggi modificato oltre a posizioni, colori o nomi di file. Ogni riassunto elenca i test toccati e perché.
- **Player.** I test usano un player finto e non provano il disegno sopra mpv. T8 guarda un video vero della demo; HDR e Dolby Vision restano alla prova dello sviluppatore.
- **Dati finti.** Immagini, nomi e badge della demo non sono quelli dell'istanza: titoli lunghi, cataloghi strani e versioni piene di badge può vederli solo lui. T1 mette nelle scene i casi difficili già noti.
- **Impostazioni sopra la pagina.** Un clic o un tasto potrebbe arrivare a ciò che sta sotto. T3 lo prova con un clic nel vuoto e con la rotella.
- **Correzioni tardive.** Se in T10 non gli piace una scelta comune, si cambia in `theme.rs` o in un componente e si rifanno le immagini con un comando. Se invece vuole un'altra disposizione, è un cambio di piano e lo decide lui.
- **Coder esterno su file grandi.** `src/ui.rs` è di 19.682 righe: ogni brief dà righe precise e un cambio alla volta. T3, T4 e T8 possono richiedere più giri.
- **Controllo troppo severo o troppo largo.** Se blocca codice legittimo verrà aggirato, se è largo non prova nulla. T9 lo prova con errori messi apposta, e T10 guarda con gli occhi.

## Changes
- 2026-12-30 planner: added T13 — Prove mute: i test del player non fanno più sentire bip
- 2026-12-30 router: T1 next -> done
- 2026-12-30 router: T13 next -> done
- 2026-12-30 router: T2 next -> done
- 2026-12-30 router: T3 next -> done
- 2026-12-31 router: T4 next -> done
- 2026-12-31 router: T5 next -> done
- 2026-12-31 planner: added T14 — Flussi pronti dalla scheda: versioni cercate e primo flusso preparato prima di premere Riproduci
- 2026-12-31 planner: added T15 — Scheda delle serie: aprirsi sulla stagione e sull'episodio a cui si è arrivati, con gli episodi subito
- 2026-12-31 planner: added T16 — Avvio istantaneo: profili e Home subito da ciò che è salvato sul PC, poi aggiornati
- 2026-12-31 planner: added T17 — Ricerca istantanea sui cataloghi: risultati a ogni lettera, senza schermata di attesa
- 2026-12-31 router: T6 next -> done
- 2026-12-31 router: T7 next -> done
- 2026-12-31 router: T8 next -> done
- 2026-12-31 router: T9 next -> done
- 2026-12-31 router: T17 next -> done
- 2026-12-31 router: T16 next -> done
- 2026-12-31 router: T15 next -> done
- 2026-12-31 router: T14 next -> done
- 2026-12-31 router: T10 next -> done
- 2026-12-31 router: T11 next -> done
- 2026-12-31 router: T12 next -> done
- 2026-12-31 planner: added T18 — Misure adattate allo schermo: locandine più grandi e schede di film e serie che crescono con la finestra
- 2026-12-31 planner: added T19 — Correzioni dalle sue prove: menu col tasto destro, rimozioni, barra di avanzamento e rotellina nei profili
- 2026-12-31 planner: added T20 — Avvio del video: scoprire perché sull'istanza vera la preparazione dalla scheda non fa partire prima, e correggere
- 2026-12-31 planner: added T21 — Exe di prova dopo le correzioni: compilare, provare l'avvio e preparare le prove per lo sviluppatore
- 2026-12-31 planner: added T22 — Ricerca istantanea su TMDB: trovare mentre scrive anche i titoli mai visti, con filtri propri
- 2026-12-31 router: T18 next -> done
- 2026-12-31 router: T19 next -> done
- 2026-12-31 router: T20 next -> done
- 2026-12-31 router: T22 next -> done
- 2026-12-31 router: T21 next -> done
- 2026-12-31 planner: added T23 — Filtri della ricerca personalizzabili dalle Impostazioni: voto, numero di voti e altre scelte
- 2026-12-31 router: T23 next -> done
- 2026-12-31 planner: added T24 — Scelta della fonte di ricerca: solo TMDB, solo AIOStreams o entrambi
- 2026-12-31 router: T24 next -> done
