# Phase 2.4 — Stile e Home: creare lo stile comune e i pulsanti disegnati, poi rifare la Home        (implements GENERATION_PLAN.md phase 2.4)
Milestone: la Home dell'app ha l'aspetto che lo sviluppatore ha visto e approvato in anteprima, con pulsanti disegnati e angoli leggermente smussati su poster e banner; lo controlla aprendo l'exe di prova sulla propria istanza
Approved: 2026-12-30   Planner: claude-sonnet-5-6/medium   Plan-hash: dab267ec54e2ce6415a47a50678e8fa558db6a500965e1af051d9986012f4e71

## Context

Situazione letta nel repo il 2026-12-30 (commit `ab490e5`) e nella copia di Antigravity (commit `e5a14cb`):

- La variante è già scelta (R50, I22): `variant-1-refined.png`, `-900.png` e `-hover.png` in `C:\Users\97pap\Desktop\StreamFast-antigravity\design`. Parole dello sviluppatore: "va bene, semplice", ma gli sembra ancora AI slop: "quando arrivi a quel punto lavoraci per bene". Non si disegnano varianti nuove: si cura questa.
- Che cosa non gli piace: fondi marroni con accento oro, titoli con grazie, pannelli in riquadri. Li legge come design da IA (R51).
- Antigravity ha portato quella variante in egui: `src/theme.rs`, `src/widgets.rs`, `examples/home_preview.rs`, `examples/pages_preview.rs`. Parole sue: "e ancora un po buggata ma almeno ce l'abbiamo, poi ci lavori anche tu tanto". Si parte da lì dopo revisione (R59). Antigravity non riceve altro lavoro.
- La copia è nata prima delle fasi 2.2 e 2.3: il suo `src/ui.rs` è vecchio e non si guarda. I numeri di riga di `INTEGRATION_NOTE.md` non valgono (R60): valgono quelli di `## Interfaces`.
- `theme.rs` e `widgets.rs` si possono copiare da soli, senza librerie nuove. Si copiano i file, non i commit: niente merge né cherry-pick, perché quei commit portano anche `design/img`.
- Mai nel repo: `design/img` (locandine protette, repo pubblico) e qualunque immagine che ne contenga una, comprese le schermate dell'anteprima. Restano in `.run/2.4/`, che git ignora.
- `badges.rs`, `badge_prefs.rs`, `labels.rs`, `i18n.rs` restano nella copia: fasi 2.6, 2.7, 2.8. Restano lì anche `draw_poster_label` e `poster_card_texture_with_label` di `widgets.rs`, che servono solo alla 2.7. `pages_preview.rs` serve alla 2.5 e ha impostazioni inventate: non si porta.
- Oggi la Home è disegnata dentro `src/ui.rs` (20.247 righe, circa 8.200 prima dei test): colori in costanti in cima e in più di 70 punti sparsi, angoli dritti su banner e poster, frecce scritte con `<` e `>`, quattro pulsanti `X` nelle finestre.
- `.strong()` in egui cambia solo il colore, non il peso del carattere: quasi tutti i titoli di oggi sono quindi in Inter Regular. Il peso vero si ha solo con le famiglie `inter_semi` e `inter_bold`.
- La barra in alto è su tutte le pagine e la scheda del poster è usata anche da Film, Serie, ricerca, catalogo aperto e titoli simili: cambieranno anche lì. Il resto di quelle pagine resta vecchio fino alla 2.5, e per questo tra 2.4 e 2.5 non si pubblica (R37).
- La 1.3.0 è pronta nel commit `a51972c` e aspetta le prove dello sviluppatore. Questa fase non riscrive la storia, non cambia numero di versione né `RELEASE_NOTES.md`, non tocca `target/trial/` e `target/trial-2.3/`, non esegue `cargo clean`. Il tag si mette su `a51972c` in qualunque momento, anche a fase in corso.
- Vincoli ereditati: L1 (player, aggiornamento, finestre: cambia l'aspetto, non i meccanismi); L2 (segreti e indirizzo dell'istanza mai in log, errori, test, commit); test e agenti mai sull'istanza reale; codice nuovo in file nuovi; nessuna attesa sul thread dell'interfaccia; testi in italiano; nessuna libreria nuova; Home fluida con circa 36 cataloghi (R40).
- Coder: solo `opencode-go/deepseek` (R1). Se fallisce: trovare la causa, correggere il brief, ritentare 2 volte; poi `blocked`. Le scelte di aspetto le fa l'esperto e le scrive nel brief come numeri e colori, mai "rendilo più bello".
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash. Oggi `cargo test` passa con 480 test. Ogni task che ne aggiunge aggiorna il numero in `HOW_WE_WORK.md`.

**Che cosa rende generica la variante scelta** (lettura delle immagini, 2026-12-30; la ricerca R2.4-003 non ha trovato misure pubblicate da altre app, quindi è un giudizio, e l'ultima parola è dello sviluppatore):
- Un bordo intorno a tutto: banner, ogni scheda, ogni pulsante, ogni icona, la voce "Home".
- L'accento in cinque posti insieme: marchio, voce attiva, "Riproduci", puntini, barre di avanzamento.
- Testi quasi tutti della stessa misura e dello stesso peso; nella versione egui anche il carattere sbagliato (quello di egui al posto di Inter) e gli spazi verticali schiacciati.
- Decorazioni che non servono: puntini e frecce del banner, pillola intorno alla voce attiva.

**Direzione per l'anteprima (T3)**, da provare con gli occhi e correggere:
- Fondo quasi nero neutro, uguale in barra e pagina, senza dominante marrone. Nessun bordo su banner, schede e icone: si separa con spazio, luce e peso del testo. Un bordo compare solo per dire qualcosa: passaggio del mouse, fuoco da tastiera.
- L'accento solo dove porta un'informazione: avanzamento e poco altro. "Riproduci" si distingue per contrasto. Il rosso di oggi è anche quello dell'icona dell'app (`assets/icon.png`); l'oro è quello dell'immagine scelta: si mostrano entrambi.
- Inter con pesi veri e pochi gradini di misura ben distanti: nome del titolo, titolo di riga, nome della scheda, testo secondario.
- Voce attiva della barra riconoscibile dal testo, non da una pillola. Icone senza riquadro, con area cliccabile di almeno 36 px e suggerimento al passaggio del mouse.
- Un solo raggio piccolo per le immagini (tra 6 e 10), barra di avanzamento compresa dentro l'angolo. Banner sfumato verso il fondo sul lato del testo, leggibile anche con immagini chiare.
- Riga successiva sempre un po' visibile sotto il banner a 1240x760, la finestra iniziale dell'app.

## Rationale

- L'aspetto si decide in un'anteprima separata (T3, T4) e solo dopo entra nell'app (T5-T7): è la richiesta dello sviluppatore, e correggere un'anteprima costa meno che correggere `src/ui.rs` con 480 test intorno.
- Anteprima e app chiamano gli stessi componenti: ciò che lui approva è ciò che arriva nell'app, non una copia da rifare.
- T1 e T2 vengono prima perché l'anteprima deve già usare Inter e componenti senza i difetti trovati: altrimenti lui giudicherebbe dei difetti, non il disegno.
- T3 e T4 sono due soste. Nella prima vede e commenta; nella seconda conferma che le correzioni sono quelle che voleva. Se alla prima approva già, T4 si chiude senza modifiche.
- Nell'app si procede dall'alto in basso: barra e stile generale, banner e "Continua a guardare", righe e schede. Ogni passo è un commit che funziona.
- Il server finto e le immagini finte bastano per provare i meccanismi, non per giudicare l'aspetto: per l'anteprima si leggono immagini vere da una cartella locale passata a mano, e la prova finale è un exe sulla sua istanza.
- La finestra comune si crea in T2 ma si applica nella 2.5, che rifà tutte le finestre. Qui cambiano solo i loro quattro pulsanti `X`.

## Interfaces

Da R2.4-001 e R2.4-002, ricontrollato nel codice il 2026-12-30. Righe di `src/ui.rs` al commit `ab490e5`: dopo T1 si spostano, cercare per nome.

**Repo, stile di oggi**
- Costanti `src/ui.rs:49-74`: `BG_DARK` (10,12,16, `pub(crate)`, usata anche da `src/start_screen.rs:8`), `BG_HERO`, `BG_SURFACE`, `BG_CARD`, `BG_CARD_HOVER`, `BORDER_SUBTLE`, `ACCENT_RED` (229,9,20), `TEXT_PRIMARY` (`pub(crate)`), `TEXT_MUTED`, `PLACEHOLDER_COLOR`; `POSTER_W` 212, `POSTER_H` 312, `CATALOG_ROW_H` = 28+12+`POSTER_H`+28, `LANDSCAPE_W` 304, `LANDSCAPE_H` 171, `NEAR_CARDS_W` 680, `HERO_H` 460; `ROUND_SM` 6, `ROUND_MD` 10, `ROUND_LG` 12; `SCRIM_COLOR`.
- `fn apply_theme(&mut self, ctx: &egui::Context)` `:678`: carica Inter una volta sola (`style_applied`), famiglie `FontFamily::Name("inter_semi")` e `("inter_bold")`, poi i `Visuals`. Chiamata a ogni `update`.
- `fn title_font_family(ctx: &egui::Context) -> egui::FontFamily` `:7389`: Inter Bold se caricato, altrimenti `Proportional`.
- `pub(crate) fn cover_uv(tex_size: Vec2, rect_size: Vec2) -> Rect` `:7848`; `fn cover_uv_biased(tex_size: Vec2, rect_size: Vec2, v_bias: f32) -> Rect` `:7852`; `fn paint_horizontal_gradient(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32)` `:7870`; `fn paint_vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32)` `:7882`; `fn truncate_text(s: &str, max_chars: usize) -> String` `:8086`.
- Icone già disegnate, del player: `fn draw_icon_back(painter: &egui::Painter, c: Pos2, color: Color32)` `:8125`, `draw_icon_play` `:8132`, `draw_icon_pause` `:8144`, `fn draw_icon_volume(painter: &egui::Painter, c: Pos2, muted: bool, color: Color32)` `:8157`, `draw_icon_fullscreen` `:8185`. Non si toccano: sono della 2.5.

**Repo, Home**
- `fn render_top_bar(&mut self, ctx: &egui::Context)` `:2463`: pannello `navbar` alto 60. Contiene: marchio cliccabile; Home, Film, Serie (solo con `manifest` e fuori da `View::Profiles`); campo di ricerca `search_query` con filtro immediato, invio e attesa di 180 ms; pulsante o stato dell'aggiornamento (`available_update`, `update_in_progress`); "Impostazioni" (`show_settings_modal`); immagine o nome del profilo (`show_profile_menu`) oppure "Connetti"; rotella di caricamento. Sotto, il pannello `update_banner` alto 28 con "Chiudi" `:2680`.
- `fn render_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context)` `:3681`: scorrimento verticale con id `("browse_scroll", self.nav, search_active)` `:3709`.
- Banner `:3761-4044`: `fn hero_item(&self) -> Option<CatalogItem>` `:3578` (primo titolo del primo catalogo già arrivato; un solo titolo, nessuna rotazione). Sfondo e logo si chiedono a ogni fotogramma con `images.want(...)`; se lo sfondo manca c'è il poster intero. Logo e nome: `show_title(ui, galley, &look, logo, &name, BANNER_LOGO_MAX)` (`src/title_logo.rs:163`, massimo 420x130) e `TitleLogoWaits::look` `:115`. "Riproduci" imposta `play_item`, "Altre info" `open_detail_id`.
- `fn draw_landscape_row(ui: &mut egui::Ui, row_id: &str, title: &str, items: &[CatalogItem], images: &mut ImageShelf, offsets: &mut HashMap<String, f32>) -> Option<String>` `:6779`, solo Home; il clic fa partire il video (`play_from_resume`).
- `fn draw_catalog_row(ui: &mut egui::Ui, row_id: &str, title: &str, items: Option<&[CatalogItem]>, images: &mut ImageShelf, offsets: &mut HashMap<String, f32>, show_top10: bool, open_catalog: &mut bool) -> Option<String>` `:6890`, solo Home; `items: None` disegna i segnaposto con la stessa altezza; il titolo cliccato apre il catalogo; numeri e riquadro "TOP 10" se `show_top10`.
- `fn draw_poster_grid(ui: &mut egui::Ui, items: &[CatalogItem], images: &mut ImageShelf) -> Option<String>` `:7122`: Film, Serie, ricerca, catalogo aperto.
- `fn draw_poster_card(ui: &mut egui::Ui, item: &CatalogItem, images: &mut ImageShelf, kind: ImageKind, view_priority: Priority, near: Rect, card_w: f32, poster_h: f32) -> bool` `:7219`: riserva `card_w` x (`poster_h` + 28), non disegna fuori da `near`, chiede l'immagine, disegna barra di avanzamento e nome, menu col tasto destro (preferiti, voto, visto, "Rimuovi da Continua a guardare").
- `fn near_rect(ui: &egui::Ui) -> Rect` `:6774`; `fn draw_load_error(ui: &mut egui::Ui, text: &str)` `:6762`; `fn paint_notice(ctx: &egui::Context, text: &str, until: Instant, border: Color32)` `:6735`, chiamata da `render_notice` `:6404`.
- Caratteri usati come icone: `>` `:6802` e `:6938`, `<` `:6816` e `:6949` (Home); `X` `:2962` (impostazioni), `:4376` (catalogo aperto), `:4555` (versioni), `:5303` (scheda).
- `CatalogItem` `src/types.rs:97`: `id, media_type, name, poster, backdrop, logo, landscape: Vec<String>, description, release_info, imdb_rating, progress_percent: Option<f32>, resume_position_secs: Option<f64>, episode_of: Option<EpisodeOf>, genres, cast`, più `poster_shape, imdb_id, tmdb_id, poster_rgba`. `EpisodeOf` `:90`: `series_id: String, season: Option<u32>, number: Option<u32>`.
- `src/main.rs:11`: `--smoke-test`, `--mock-demo`, `--mock-demo-jellyfin`; finestra 1240x760, minimo 900x560.

**Dati che il disegno mostra e l'app non ha**
- Nel banner "2h 46m", "4K HDR" e "ITA / ENG": durata, qualità e lingue non arrivano con gli elenchi. Il banner usa solo tipo, anno, IMDb e trama.
- "22 min rimasti" non arriva, ma si calcola quando ci sono entrambi i valori: `resume_position_secs * (100 - progress_percent) / progress_percent`. Se ne manca uno, la scritta non c'è.
- Nome e puntata su due righe: in "Continua a guardare" il nome di un episodio arriva già unito, "Serie · S1E4" (`src/aiostreams.rs:825-832`). La seconda riga usa `episode_of`; il nome non va ripetuto, e gli altri usi di `item.name` (avvisi, schermata di avvio) restano come sono.

**Copia di Antigravity** (`C:\Users\97pap\Desktop\StreamFast-antigravity`)
- `src/theme.rs`: colori, raggi, spazi e misure come costanti; `pub fn apply_theme(ctx: &egui::Context)`, `is_compact(width: f32) -> bool` (soglia 980), `page_padding(width: f32) -> f32`. Non carica Inter.
- `src/widgets.rs:11` `pub enum Icon { Play, Close, ChevronLeft, ChevronRight, Info, Search, Settings, User }`; `:231` `draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32)`; `:290` `icon_button(ui: &mut egui::Ui, icon: Icon, size: f32, rounding: f32, tooltip: &str) -> Response`; `:372` e `:385` `primary_button` / `secondary_button(ui: &mut egui::Ui, label: &str, icon: Option<Icon>) -> Response`; `:398` `section_header(ui: &mut egui::Ui, title: &str)`; `:408` `top_bar(ui: &mut egui::Ui, nav_items: &[&str], active: usize, compact: bool) -> (Option<usize>, Option<Icon>)`.
- `:542` `poster_card(ui, size: Vec2, top: Color32, bottom: Color32, _label: &str) -> Response`; `:738` `poster_card_texture(ui, size: Vec2, tex: &TextureHandle) -> Response`; `:578` `continue_card(ui, width: f32, top: Color32, bottom: Color32, title: &str, subtitle: &str, progress: f32) -> Response`; `:660` `continue_card_texture(ui, width: f32, tex: &TextureHandle, align_y: f32, title: &str, subtitle: &str, progress: f32) -> Response`.
- `:31` e `:58` sfumature, `:86` `cover_uv(tex_size: Vec2, rect_size: Vec2, align_y: f32) -> Rect`, `:106` `paint_texture_cover(painter, rect: Rect, tex: &TextureHandle, rounding: f32, align_y: f32)`, `:126` `fit_contain(tex_size: Vec2, max_size: Vec2) -> Vec2`, `:135` `load_local_texture(ctx, name: &str, path: &Path) -> Option<TextureHandle>`: in parte doppioni di funzioni di `src/ui.rs`.
- `examples/home_preview.rs`: opzione per la schermata `:523-534`, scatto al quarto fotogramma `:438-464`, immagini da `design/img` con percorso fisso `:125-135`.
- Difetti trovati leggendo (R2.4-001): Inter mai caricato; barra di avanzamento con angoli dritti che escono dall'immagine `:614-627`, `:694-707`; bordo al passaggio del mouse fuori dallo spazio riservato `:551`; nomi lunghi tagliati di netto, senza puntini `:638`, `:719`; sfumatura arrotondata senza bordi morbidi e con un'allocazione a ogni fotogramma `:155-227`; voci della barra che spariscono in silenzio se manca spazio `:477`; misure fisse nei pulsanti `:327-332`; nessuno stato disattivato, nessun fuoco da tastiera; nessuna attenzione a ciò che è fuori vista.

**egui 0.29** (R2.4-003)
- Immagine con angoli: rettangolo con `fill_texture_id` e `uv` (`epaint::RectShape`). `Painter::image` disegna invece una `Shape::Mesh` senza angoli.
- Forme piene solo se convesse; una sfumatura è una `Mesh` di vertici colorati, senza bordi morbidi. Spaziatura tra lettere: `TextFormat::extra_letter_spacing`.
- Schermata: `ViewportCommand::Screenshot`, poi `Event::Screenshot { image, .. }`; si scrive con `fixtures::encode_png_rgba` (C0024).

## Cookbook

- C0024: vedere che cosa disegna davvero l'app, con la schermata fatta dall'app stessa.
- C0028: guardare tutti i casi del logo in banner e scheda, anche a 900x560, e provare che nulla si sposta.
- C0012, C0013: quali righe e quali poster si chiedono scorrendo.
- C0014: tenere ferma la pagina quando qualcosa sopra cambia altezza.
- C0016: niente disegnato fuori dai bordi di una finestra che scorre.
- C0023, C0029: tempi delle immagini; da quale fonte viene un'immagine disegnata.
- C0032: exe di prova con libmpv dentro (T8).

## Research

- R2.4-001: revisione di `theme.rs`, `widgets.rs` e anteprime di Antigravity: firme, difetti, intenzioni del disegno non portate. Una riga da non seguire: dice che le costanti trasparenti di `theme.rs` sono sbagliate e che il loro test fallisce. In egui 0.29 `from_rgba_unmultiplied` lavora in luce lineare (`ecolor-0.29.1/src/color32.rs:103`), quindi un rosso più alto dell'alfa è normale. T1 esegue il test e lo dimostra.
- R2.4-002: mappa della Home, della barra e dei test al commit `ab490e5`. Due correzioni: i pulsanti `X` esistono (quattro, elencati sopra) e `src/ui/tests/` ha sei file di test.
- R2.4-003: immagini con angoli, forme, sfumature e schermate in egui 0.29. Sulla parte di disegno non ha trovato misure pubblicate da altre app.
- R0-003 e R0-004 (`phase-ends/phase-2.1/research/`): stile, pulsanti con caratteri e flusso della Home prima della 2.1; numeri di riga vecchi.
- Nessun rapporto copre il gusto dello sviluppatore oltre a R50-R52: lo coprono le soste di T3 e T4.

## Developer decides

- Banner con un titolo solo, oppure più titoli da scorrere. L'immagine scelta ha frecce e puntini; l'app di oggi mostra un titolo solo. Consiglio: un titolo solo, senza frecce né puntini. È più semplice, scarica meno, e quei puntini sono una delle cose che danno l'aria generica.
- Schermate di app o siti che ti piacciono: se ne hai una o due, mandale prima dell'anteprima (T3). Consiglio: bastano due, anche solo per un dettaglio. Se non ne mandi, si procede con la direzione scritta nel Context.

## Triage

- I21: drop -- superata dalla scelta della variante 1 refined (I22, R50)
- I22: T3 -- la variante scelta si cura e si mostra allo sviluppatore prima di metterla nell'app
- I23: T3 -- le schermate che manda diventano riferimento; la richiesta è in `## Developer decides`
- I24: T1 -- `theme.rs` e `widgets.rs` entrano dopo revisione; l'anteprima in T3; `design/img` mai nel repo
- P2.3-1: T9 -- `target/trial/` e `target/trial-2.3/` restano intatte finché lo sviluppatore non riferisce sulle prove

## Tasks

- T1 | done | title: Base dello stile: portare nel repo colori, misure e componenti di Antigravity, corretti e con Inter | coder: opencode-go/deepseek | files: src/theme.rs, src/widgets.rs, src/lib.rs, src/ui.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.4-001, R2.4-002 | done-when: `src/theme.rs` e `src/widgets.rs` sono nel repo e compilano senza avvisi nuovi; Inter Regular, SemiBold e Bold si caricano da un solo punto in `theme.rs`, usato da app e anteprima; ogni difetto elencato in `## Interfaces` è corretto, con un test dove si può misurare (barra di avanzamento dentro l'angolo, nome lungo con i puntini, nulla fuori dallo spazio riservato, fuoco da tastiera e stato disattivato, area cliccabile di almeno 36 px); nessun doppione di `cover_uv` e delle sfumature; l'app ha lo stesso aspetto di prima; `cargo test` verde
  note: codice già scritto da rivedere con un elenco chiuso di difetti: adatto a DeepSeek. Due brief: prima copia, caratteri e doppioni; poi i difetti dei componenti.
  Fuori dalla copia: `draw_poster_label`, `poster_card_texture_with_label` (2.7) e `load_local_texture`, che va nell'anteprima di T3.
  `src/ui.rs` in questo task perde solo il caricamento dei caratteri e i doppioni: le sue costanti di colore restano. Il commit dice da quale commit della copia vengono i file (M11).
- T2 | done | title: Componenti mancanti: aggiungere campo, avviso, finestra, riga con frecce disegnate e segnaposto | coder: opencode-go/deepseek | deps: T1 | files: src/theme.rs, src/widgets.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.4-001, R2.4-002, T1 | done-when: esistono, con i soli valori di `theme.rs`, il campo di testo con lente e pulsante per svuotarlo, l'avviso normale e di errore, la cornice di finestra con titolo e chiusura disegnata, l'intestazione di riga con titolo cliccabile e frecce che si spengono a inizio e fine riga, la scheda in caricamento e quella senza immagine col nome, il numero della Top 10; ogni componente ha un test di misura e di clic; un test fallisce se in `widgets.rs` compare un colore scritto a mano; `cargo test` verde
  note: componenti piccoli e descritti per intero nel brief, provabili con test: DeepSeek. I valori di aspetto sono provvisori: li fissa T3.
  Se `widgets.rs` supera circa 1.500 righe si divide in file (icone, pulsanti, schede). La cornice di finestra la applica la 2.5.
- T3 | done | title: Anteprima della Home: curare la variante scelta e mostrarla allo sviluppatore prima dell'app | coder: opencode-go/deepseek | deps: T2 | files: examples/home_preview.rs, src/theme.rs, src/widgets.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.4-001, R2.4-002, R2.4-003, T1, T2 | review: yes | done-when: `cargo run --example home_preview` disegna barra, banner, "Continua a guardare", righe di poster e una riga Top 10 con i componenti di `widgets.rs`; con `--art <cartella>` usa immagini vere lette da lì, senza usa immagini generate; `--size` e `--screenshot` salvano un PNG; lo sviluppatore ha davanti le schermate elencate nella nota e ha detto che cosa cambiare
  note: la direzione è nel Context; l'esperto la traduce in numeri, guarda ogni schermata con Read e corregge prima di mostrarla. DeepSeek scrive il codice, non sceglie l'aspetto. Mettere in conto due o tre giri.
  Immagini vere: `--art C:/Users/97pap/Desktop/StreamFast-antigravity/design/img`, solo a riga di comando. Nessun percorso fisso nel codice, nessuna copia nel repo; i PNG vanno in `.run/2.4/t3/`.
  Schermate: 1240x760 (finestra iniziale), 1920x1080, 900x560 (minimo); mouse sopra una scheda e sopra una freccia; pagina scorsa alle righe. Casi difficili in una sola immagine: titolo lungo senza logo, sfondo chiaro, scheda senza immagine, nome lungo, catalogo in caricamento.
  Colore: la schermata a 1240x760 due volte, con il rosso dell'app e con l'oro dell'immagine scelta, cambiando solo l'accento. Non sono varianti nuove. L'esperto dice quale consiglia e perché.
  Solo dati che l'app ha davvero (vedi `## Interfaces`): niente durata, qualità o lingue nel banner, niente opzioni inventate. Nella barra ci sono tutti gli elementi di oggi: ricerca, aggiornamento, impostazioni, profilo.
  Alla sosta, prima di mostrare, l'esperto confronta le schermate con "Che cosa rende generica la variante" e dice in una riga che cosa resta debole. Domande allo sviluppatore, al massimo tre: quale colore; che cosa stona; che cosa toglierebbe.
- T4 | done | title: Correzioni all'anteprima: applicare le osservazioni dello sviluppatore e avere il suo sì | coder: opencode-go/deepseek | deps: T3 | files: examples/home_preview.rs, src/theme.rs, src/widgets.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T3, R2.4-002 | review: yes | done-when: ogni osservazione fatta in T3 è applicata, o c'è scritto perché no; le schermate prima e dopo sono state mostrate insieme; lo sviluppatore ha detto che la Home può entrare nell'app; colori, misure e raggi approvati sono in `theme.rs` e `cargo test` è verde
  note: modifiche precise dettate dalle sue parole: DeepSeek. Se in T3 ha già approvato, il task si chiude subito senza modifiche e senza chiedergli altro.
  Le sue parole vanno riportate tali e quali nel riepilogo del task: la 2.5 applica lo stesso stile al resto dell'app e parte da lì.
  Se chiede qualcosa che cambia il funzionamento, come un banner che scorre, è una modifica al piano, non una correzione.
- T5 | done | title: Barra in alto nell'app: applicare lo stile approvato a barra, ricerca, avvisi e fondo | coder: opencode-go/deepseek | deps: T4 | files: src/ui.rs, src/theme.rs, src/widgets.rs, src/start_screen.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T4, R2.4-002 | done-when: su ogni pagina la barra è quella approvata e conserva ogni funzione di oggi: marchio, Home, Film, Serie, ricerca immediata e con invio, aggiornamento e suo avanzamento, impostazioni, profilo o "Connetti", caricamento; a 900 px di larghezza nulla si sovrappone o sparisce, nemmeno con l'aggiornamento disponibile; avvisi e banner di aggiornamento usano i componenti; fondo e stile generale vengono da `theme.rs`; `cargo test` verde
  note: sostituzione di un disegno con funzioni che restano uguali, coperta da test: DeepSeek.
  Le pagine non ancora rifatte devono restare leggibili sul fondo nuovo: guardare accesso, profili, scheda, versioni e impostazioni con C0024. Le vecchie costanti di `src/ui.rs` che servono solo a quelle pagine restano fino alla 2.5.
  L1: i veli delle finestre restano sotto il livello delle finestre, e la barra non cambia l'ordine dei livelli.
- T6 | done | title: Banner e Continua a guardare: portarli nell'app con angoli smussati e pulsanti disegnati | coder: opencode-go/deepseek | deps: T5 | files: src/ui.rs, src/home_view.rs, src/lib.rs, src/title_logo.rs, src/widgets.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T4, T5, R2.4-002, phase-ends/phase-2.3/tasks/T5.md, phase-ends/phase-2.3/tasks/T6.md | done-when: banner e "Continua a guardare" sono quelli approvati, con angoli smussati anche sulle immagini; il logo resta intero e nulla si sposta quando arriva; senza sfondo o senza logo il banner resta leggibile; un episodio mostra stagione e numero, i minuti rimasti compaiono solo se calcolabili; clic, avvio diretto, menu col tasto destro ed errori funzionano come prima; `cargo test` verde
  note: il disegno è già approvato e i comportamenti hanno test: DeepSeek. Due brief: banner, poi la riga.
  Il codice che disegna la Home esce da `src/ui.rs` nel file nuovo `src/home_view.rs`; stato e richieste di rete restano dove sono.
  Un'immagine con angoli non è più una `Shape::Mesh`: i test che cercano le immagini solo tra le mesh vanno estesi, non tolti (vedi `## Risks`).
- T7 | done | title: Righe e poster: applicare lo stile a cataloghi, griglie, Top 10, frecce e pulsanti di chiusura | coder: opencode-go/deepseek | deps: T6 | files: src/ui.rs, src/home_view.rs, src/widgets.rs, src/ui/tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T4, T6, R2.4-002, phase-ends/phase-2.1/tasks/T4.md | done-when: righe, schede dei poster, segnaposto, numeri della Top 10 ed errori di riga sono quelli approvati, e la scheda è la stessa in Film, Serie, ricerca, catalogo aperto e titoli simili; nessun `<`, `>` o `X` è più usato come icona in `src/ui.rs`, controllato da un test; un segnaposto e la riga arrivata hanno la stessa altezza; scorrendo si chiedono le stesse righe e le stesse immagini di prima; `cargo test` verde
  note: sostituzione ripetuta e ben coperta dai test della 2.1: DeepSeek. Due brief: righe e schede; poi frecce, `X` e controllo.
  I quattro `X` (impostazioni, catalogo aperto, versioni, scheda) diventano `icon_button(Icon::Close)` senza toccare il resto di quelle finestre.
  Se cambiano le misure dei poster, `CATALOG_ROW_H`, `NEAR_CARDS_W` e i passi delle frecce si ricavano da quelle, in un solo posto.
- T10 | done   | pa-expert | coder: opencode-go/deepseek | title: Velocità: immagini e cataloghi più rapidi, Film e Serie senza blocchi | files: src/ui.rs, src/home_view.rs, src/posters.rs, src/image_cache.rs, src/aiostreams.rs, src/cache.rs, src/mock_jellyfin.rs, src/ui/tests/ | done-when: la causa di ogni lentezza è misurata o letta nel codice e scritta nel log (immagini lente, righe visibili ma non ancora cliccabili, pagine Film e Serie che dopo un po' si bloccano), le immagini si chiedono in anticipo e nella misura che serve a schermo senza differenze visibili, i cataloghi si caricano prima che si arrivi a vederli, il blocco di Film e Serie è riprodotto con il server finto e corretto, i tempi prima e dopo sono nel riepilogo, nessuna dipendenza nuova, cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: — | deps: T7 | est-ctx: — | review: no | wait-for: —
- T8 | done | title: Prova completa della Home: confrontarla con l'anteprima, misurarla e preparare l'exe di prova | coder: opencode-go/deepseek | deps: T7 | files: src/ui.rs, src/home_view.rs, src/theme.rs, src/widgets.rs, README.md, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T4, T7, phase-ends/phase-2.3/tasks/T9.md | done-when: le schermate dell'app a 1240x760, 1920x1080 e 900x560 stanno accanto a quelle approvate e ogni differenza è corretta o spiegata; `image_timing_home` non è più lenta dei numeri di 2.3 T9 oltre la variazione tra le prove; il tempo per disegnare un fotogramma della Home con 36 cataloghi è misurato prima (`ab490e5`) e dopo; l'exe con libmpv dentro è in `target/trial-2.4/` e supera `--smoke-test`; il riepilogo ha al massimo sei punti di prova per lo sviluppatore, in italiano semplice; `cargo test` verde
  note: confronto e misure li fa l'esperto; il codice delle correzioni e della misura lo scrive DeepSeek.
  Schermate dell'app con C0024, dalla demo `--mock-demo-jellyfin` e con `LOCALAPPDATA` e `APPDATA` su una cartella di prova. Exe con C0032: `assets/libmpv-2.dll` c'è solo durante la compilazione, in una cartella di uscita separata.
  Il numero di versione resta 1.3.0 e `RELEASE_NOTES.md` non cambia: questo exe non si pubblica. Dirlo allo sviluppatore, perché mostra lo stesso numero di quello in `target/trial-2.3/`.
- T9 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.4/ | coder: none | deps: T8 | done-when: ciò che serve ancora da `.run/2.4/` è al suo posto nel repo; nessun file seguito da git contiene o nomina le locandine di `design/img`; `assets/libmpv-2.dll` non c'è; `target/trial/`, `target/trial-2.3/` e `target/trial-2.4/` sono intatte
  note: l'anteprima `examples/home_preview.rs` resta: la 2.5 la usa per le altre schermate. Le schermate approvate contengono locandine vere: non entrano nel repo; ciò che conta (valori e parole dello sviluppatore) è in `theme.rs` e nel riepilogo di T4.

## Risks

- L'aspetto può non convincerlo nemmeno dopo T4. Allora si riapre T4 (T4.1) prima di toccare l'app: T5-T7 non partono senza il suo sì.
- Le immagini con angoli cambiano il tipo di forma disegnata. `src/ui.rs` (`:11255`) e i test `title_logo.rs`, `tmdb_fallback.rs`, `tmdb_key.rs`, `wide_pictures.rs` cercano le immagini tra le `Shape::Mesh`: potrebbero fallire o, peggio, passare senza guardare più nulla. `image_queue.rs` e `image_timing.rs` riconoscono già entrambe. T6 controlla che ogni test esteso fallisca ancora se l'immagine è sbagliata.
- Fino alla 2.5 l'app ha barra, Home e poster nuovi accanto a finestre vecchie. È previsto; non si pubblica in mezzo.
- Se le prove della 1.3.0 trovano un difetto, la correzione va fatta su un ramo che parte da `a51972c`, senza la grafica nuova, e poi riportata su `main`. Non blocca questa fase, ma può interromperla.
- Il banner mostra il primo catalogo già arrivato, quindi può cambiare titolo durante il caricamento (2.3 T1). Con un banner più curato si nota di più. Qui non si cambia: se in T3 o T8 disturba, è una proposta di modifica al piano.
- La demo ha titoli e immagini finti: non dice se i loghi e gli sfondi veri si leggono bene sul banner nuovo. Lo dice solo la prova dello sviluppatore con l'exe di T8.
- Linux e macOS non si provano a mano: caratteri e forme sono gli stessi, ma lì si vede solo che compila, dalla CI, dopo il suo push.

## Changes
- 2026-12-30 router: T1 next -> done
- 2026-12-30 planner: added T10 — Velocità: immagini e cataloghi più rapidi, Film e Serie senza blocchi
- 2026-12-30 router: T2 next -> done
- 2026-12-30 router: T3: lo sviluppatore ha approvato l'anteprima della Home così com'è, con il rosso (non l'oro). Nessuna correzione chiesta: T4 si chiude senza modifiche di disegno.
- 2026-12-30 router: T3 next -> done
- 2026-12-30 router: T4 next -> done
- 2026-12-30 router: T5 next -> done
- 2026-12-30 router: Chiarito il punto 12 per il lavoro sulla velocità: nelle pagine Film e Serie dell'istanza vera, dopo aver scorso un bel po', smettono solo di arrivare titoli nuovi; l'app non si blocca. Cercare la causa nel caricamento a pagine dei titoli.
- 2026-12-30 router: T6 next -> done
- 2026-12-30 router: T7 next -> done
- 2026-12-30 router: T10 next -> done
- 2026-12-30 router: T8 next -> done
- 2026-12-30 router: T9 next -> done
