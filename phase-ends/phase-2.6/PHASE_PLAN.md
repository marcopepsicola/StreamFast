# Phase 2.6 — Badge delle versioni: stile del gist, tutte le lingue e scelta di quali vedere        (implements GENERATION_PLAN.md phase 2.6)
Milestone: l'elenco delle versioni mostra i badge nello stile del gist dello sviluppatore, senza scaricare nulla, con "?" su ciò che è dedotto dal titolo, e la sezione Badge delle impostazioni decide quali vedere; lo sviluppatore lo controlla con l'exe di prova sulla propria istanza
Approved: 2026-12-31   Planner: claude-sonnet-5-6/medium   Plan-hash: 19d601ad37dced5012364346ab58683a340e63eff61d20b6bfe4136df14307b0

## Context

Situazione letta nel repo il 2026-12-31 (commit `057c2f8`, versione 1.4.0).

**Che cosa c'è oggi**
- I badge si disegnano solo nella finestra delle versioni: `draw_aiostreams_badges_with_pref` in `src/ui/versions_view.rs`. Decide che cosa mostrare e lo disegna nello stesso punto, rileggendo il titolo a ogni fotogramma.
- Sono rettangoli pieni: verde = dato letto, giallo = dato dedotto dal titolo, più blu, arancio, viola e grigio. Nessun "?".
- Lingue: `normalize_lang_code` ne riconosce 25, `detect_languages` (titolo) 10, i sottotitoli dal titolo 6. Una lingua ignota diventa le sue prime tre lettere ("Multi" dà MUL, "Dual Audio" dà DUA).
- Dolby Vision e HDR10 insieme non si possono mostrare: `DynamicRange` è un valore solo. DTS:X e DTS-HD MA diventano "DTS". Edizione, IMAX, 3D e servizio non sono letti.

**Il verde di oggi non è affidabile** (R2.6-001, R2.6-002, R2.6-005). AIOStreams manda in ogni versione l'oggetto `aiostreams`. Il campo `mediaInfoQuality` vale `probe` quando il file è stato letto davvero; con `indexer`, `addon` o senza campo i dati vengono dal nome del file o da terzi. L'app non legge quel campo. Prende `languages` come se fosse letto dal file, e la riga video di `MediaStreams`, che AIOStreams ricava sempre dal nome, basta ad accendere `has_probed_media_streams`. Quindi un dato dedotto può apparire verde.

**Regola del "?" in questa fase**
- Riguarda lingue audio, sottotitoli e canali: gli stessi dati che oggi hanno verde o giallo. Gli altri badge restano senza segno, come nel gist.
- Oggetto `aiostreams` presente: certo solo con `mediaInfoQuality == "probe"` (confronto senza maiuscole), altrimenti "?".
- Oggetto assente (Jellyfin semplice): vale la regola di oggi, certo se viene da `MediaStreams`.
- Dato preso dal titolo dall'app: sempre "?".
- Il segno è il testo col "?" più il colore ambra, mai solo il colore.

**Aspetto**
- Riferimento: il gist dello sviluppatore, misure in R2.6-006, inventario in R0-006. Niente fondo né bordo sui badge con icona o su due righe; fondo scuro e bordo sottile solo su quelli che nel gist sono "styled" (1080p, 720p, SD, HDTV, DTS, DD, edizioni), CAM in rosso. Icone disegnate: altoparlante per lingue e canali, riquadro dei sottotitoli, disco per Blu-ray e Remux, chip per i codec.
- L'oro `#e3c27a` e il rosso di CAM vengono dal gist (R38) e stanno solo dentro i badge. Il resto dell'app resta come approvato: niente oro, rosso solo su barre di avanzamento e aggiornamento (R74, R85).
- Solo testo disegnato da noi: nessun logo Dolby, DTS o IMAX, nessun file SVG, nessuna libreria nuova.
- Il gist è pensato per la TV: le seconde righe ("VISION", "ATMOS") nel codice di Antigravity sono di 6-6,5 punti, illeggibili su un monitor al 100%. L'esperto sceglie altezza e misure perché ogni testo si legga a 1240x760 al 100%; se la seconda riga non ci riesce, il badge va su una riga sola con gli stessi due colori.

**Da dove si parte**: `C:\Users\97pap\Desktop\StreamFast-antigravity`, `src/badges.rs` e `src/badge_prefs.rs`, rivisti in R2.6-003 (R59, R60, R62). Si adattano, non si copiano: 26 colori e 17 misure scritti a mano, testo non allineato ai pixel, interruttori "Dimensione" e "Servizio" senza badge, un campo mancante nel file salvato fa perdere tutta la struttura. Le righe di `INTEGRATION_NOTE.md` valgono per un `src/ui.rs` vecchio. Quella cartella si legge soltanto; `design/`, esempi e note non entrano nel repo; nessun lavoro nuovo ad Antigravity.

**Gruppi e contenuto** (i 10 della generazione)
- Lingue · Sottotitoli · Risoluzione · Sorgente (Remux, Blu-ray, WEB-DL, WEBRip, HDTV, CAM ed edizioni) · HDR (DV, HDR10+, HDR10, HDR, HLG, IMAX, 3D) · Audio (Atmos, TrueHD, DTS:X, DTS-HD MA, DTS, DD+, DD, più AAC, FLAC, Opus di oggi) · Canali · Codec · Dimensione · Servizio (nome del servizio, per esempio TorBox, e "Cache").
- Accesi di partenza: Lingue, Sottotitoli, Risoluzione, HDR, Dimensione. Vale anche per chi aggiorna: è la "scelta più asciutta di oggi".
- "Ultima versione" non è un badge: resta sempre.

**Vincoli**
- L1 e `docs/PRE_PA3_STATE.md`, "Decided, not to be undone": cambia ciò che si vede, non i meccanismi (versione ricordata, preparazione in anticipo, scelta della traccia nel player, velo sotto la finestra).
- L2: niente segreti né indirizzo dell'istanza in log, errori, test, immagini, commit. Agenti e test mai sull'istanza reale: solo server finti. L'app si avvia con `LOCALAPPDATA` e `APPDATA` su una cartella di prova e la vera cartella `StreamFast` nel PATH.
- Colori e misure con un nome in `src/theme.rs`, disegno in `src/widgets/` (C0053). Testi dell'interfaccia in italiano.
- Coder: solo `opencode-go/deepseek` (R1), 2 nuovi tentativi dopo aver corretto il brief, poi `blocked`. Consegne piccole, una modifica per brief: i lavori grandi della 2.5 sono tornati a metà (T16: due consegne incomplete su cinque). L'aspetto lo decide l'esperto e lo scrive nel brief in numeri e nomi.
- `src/ui.rs` ha 19.339 righe: outline e lettura per intervalli, mai intero.
- `cargo` è `"$HOME/.cargo/bin/cargo.exe"` in Git Bash. `cargo test` passa con 944 test, 856 con `--lib`; chi ne aggiunge aggiorna i numeri in `HOW_WE_WORK.md`.
- Nessuna pubblicazione in questa fase: niente numero di versione, `RELEASE_NOTES.md` o tag. Le cartelle `target/trial*` restano; niente `cargo clean`.
- Fuori: etichette sui poster (2.7), traduzione dei testi (2.8), temi stagionali e le altre idee del 2026-12-31 (Gen 3).

## Rationale

- Prima i dati (T1, T2), poi la scelta di che cosa mostrare (T3), poi il disegno (T4, T5), poi le impostazioni (T6): ogni task lascia l'app funzionante e i test verdi, e nessuno tocca insieme lettura dei dati e aspetto.
- T3 separa la decisione dal disegno in una funzione senza egui: elenco, filtro e anteprima nelle impostazioni usano la stessa, e "nascosto ma valido per il filtro" si prova senza finestra.
- Codice della lingua e testo del badge restano separati: "Portuguese (Brazil)" deve dare il badge PT-BR ma per la traccia del player vale ancora PT, e "Latino" vale ancora ES.
- Una sola sosta, T7, quando badge e impostazioni ci sono già: l'aspetto non lo giudica un test, e la risposta alla sosta vale quasi sempre anche per la chiusura.
- "In libreria" resta fuori: AIOStreams non manda quel dato (R2.6-001) e il gist non ha l'immagine.
- "0 versioni" mentre cerca (R110) entra in T5: stessa finestra, poche righe.

## Interfaces

Righe al commit `057c2f8`.

**Dati** (R2.6-005, R2.6-001, R2.6-002)
- `src/types.rs:273` `pub struct StreamVersion { name, title, url: String, resolution: Option<String>, video_codec: Option<VideoCodec>, audio_codec: Option<AudioCodec>, dynamic_range: DynamicRange, dolby_atmos: bool, size_label: Option<String>, is_cached: bool, probed_audio_langs: Vec<String>, probed_sub_langs: Vec<String>, probed_audio_channels: Option<u32>, has_probed_media_streams: bool, version_id: Option<String>, release: Option<String>, server_cached: Option<bool> }`. Letterali: `src/aiostreams.rs:2837` e `src/ui/screens.rs:751`. Campi nuovi con `#[serde(default)]`.
- `src/types.rs:242` `enum VideoCodec { H264, Hevc, Av1, Vp9, Unknown(String) }`; `:251` `enum AudioCodec { Aac, Opus, Flac, Ac3, Eac3, TrueHd, Dts, Unknown(String) }`; `:263` `enum DynamicRange { Sdr, Hdr10, Hdr10Plus, Hlg, DolbyVision }`.
- `src/aiostreams.rs:389` `struct JfAioMeta { id, release, resolution, encode: Option<String>, visual_tags ("visualTags"), audio_tags ("audioTags"), audio_channels ("audioChannels"), languages: Vec<String>, cached: Option<bool> }`. Da aggiungere, dalla stessa risposta: `quality: Option<String>`, `editions: Vec<String>`, `service: Option<String>` (id, per esempio `torbox`), `mediaInfoQuality: Option<String>`.
- Ordine di lettura in `src/aiostreams.rs`: titolo (`:2007`, `parse_stream_metadata` `:2746`), oggetto `aiostreams` (`:2008-2079`; `languages` finisce in `probed_audio_langs` a `:2071`), `MediaStreams` (`:2080-2251`, `has_probed_media_streams` a `:2244`), dimensione vera (`:2252`).
- Valori di AIOStreams: `quality` = BluRay REMUX, BluRay, WEB-DL, WEBRip, HDRip, HC HD-Rip, DVD REMUX, DVDRip, HDTV, CAM, TS, TC, SCR, Unknown; `visualTags` = HDR+DV, DV Only, HDR Only, HDR10+, HDR10, DV, HDR, HLG, 10bit, 3D, IMAX, AI, Upscaled, SDR, H-OU, H-SBS, Unknown (dai file letti anche in minuscolo); `audioTags` = Atmos, DD+, DD, DTS:X, DTS-HD MA, DTS-HD, DTS-ES, DTS, TrueHD, PCM, OPUS, FLAC, AAC, Unknown; `mediaInfoQuality` = probe, indexer, addon.
- `src/aiostreams.rs:2503` usa `server_cached.unwrap_or(is_cached)`: "Cache" segue la stessa regola.

**Lingue** (R2.6-005, elenco delle 53 in R0-006)
- `src/aiostreams.rs:2858` `pub fn normalize_lang_code(raw: &str) -> String` (25 codici; test `tests/jellyfin_metadata_test.rs:805`); `:2912` `fn extract_lang_from_stream_label(display_title: &str, title: &str) -> Option<String>`.
- `src/ui.rs:6821` `pub(crate) fn detect_languages(text: &str) -> Vec<String>`; `:6780` `fn contains_explicit_lang_tag(text: &str, code2: &str) -> bool`; `:6773` `fn contains_word(haystack_upper: &str, token: &str) -> bool`; `:6598` `fn prioritize_sub_langs(langs: &[String], preferred_sub: &str) -> (Vec<String>, usize)`; `:6698` `fn find_sub_section(raw: &str) -> Option<&str>`.
- Il player usa gli stessi codici: `src/ui.rs:6566` `fn find_matching_track_id(tracks: &[crate::player::TrackOption], target_lang: &str) -> Option<i64>`.
- Antigravity: `src/badges.rs:543` `AIOSTREAMS_LANGUAGES: [(&str, &str); 53]`; da rivedere JP (nell'app è JA), LAT, DUAL, DUB, MULTI, ORIG, UNK.

**Finestra delle versioni** (R2.6-004)
- `src/ui/versions_view.rs:23` `pub(super) fn render_versions_modal(&mut self, ctx: &egui::Context)`; `:437` `fn badge(ui: &mut egui::Ui, label: &str, fill: egui::Color32)`; `:441` `fn draw_aiostreams_badges_with_pref(ui: &mut egui::Ui, stream: &StreamVersion, raw: &str, preferred_sub: &str)`, chiamata solo a `:256`; `:577` versione per i test.
- Scritta "N versioni" `:112-116`, `streams_loading` `:133`; `src/ui.rs:2435-2437` svuota l'elenco e accende il caricamento.
- `src/ui.rs:6501` `fn stream_matches_filter(stream: &StreamVersion, filter_q: &str) -> bool`.
- `src/widgets/items.rs:181` `pub fn tag(ui: &mut egui::Ui, text: &str, fill: Color32) -> Response`: misure arrotondate ai pixel, va a capo intera. È il modello per i badge nuovi. `src/theme.rs:54-66` `BADGE_*`, `:409-411` `VERSION_BADGE_TOP_GAP`, `VERSION_BADGE_GAP`.
- Test che oggi controllano testi e colori: `src/ui.rs:8056-8268`, `src/ui/tests/versions_window.rs:246-253, 552-558, 633`.

**Impostazioni** (R2.6-004)
- `src/ui/settings_view.rs:22` `fn section_title(tab: usize) -> &'static str` (7 è `_`); barra laterale `:198-216`, gruppi "VISIONE", "ASPETTO E STILE" (oggi solo 4, Esplorazione), "APP"; `:316` `pub(super) fn render_settings_tab_content(&mut self, ui, ctx, changed: &mut bool, close: &mut bool)`. I numeri 0-7 sono usati in molti test e in `src/ui/screens.rs:1014` `fn settings_tab_of(scene: &str) -> Option<usize>`: la sezione nuova prende il numero 8, gli altri non cambiano.
- `src/types.rs:106` `AioConfig` (modello: `search_source` con `#[serde(default)]`); circa 27 letterali tra `src/` e `tests/` (`grep -rn "search_source:"`); `src/ui.rs:1013` `fn current_config(&self) -> AioConfig`, `:1042` `fn save_preferences(&self)`; prove di salvataggio `src/config.rs:207, 259`.
- `src/widgets/form.rs:42` `check_box`; non esiste un interruttore e non serve crearlo.

**Antigravity** (R2.6-003)
- `src/badges.rs:128` `badge_style(id: BadgeId) -> BadgeStyle`, `:320` `draw_badge(ui, id: BadgeId)`, `:628` `draw_language_badge(ui, name: &str, inferred: bool)`, `:650` `draw_sub_badge(ui, name: &str, inferred: bool)`, icone `:661-789`; prove da `:780`. `src/badge_prefs.rs:76` `BadgePrefs` (10 campi `bool`), `:90` i 5 accesi, `BadgeCategory::label()` con i nomi italiani.

**Forma dei pezzi nuovi** (i nomi li può cambiare l'esperto, i confini no)
- `src/languages.rs`: tabella delle 53 voci, codice dell'app, testo del badge, nomi inglesi e italiani. Nessun egui.
- `src/version_badges.rs`: `BadgeGroup` (10), `VersionBadge { group, tipo o testo, inferred: bool }`, `fn version_badges(stream: &StreamVersion, preferred_sub: &str) -> Vec<VersionBadge>`, `BadgePrefs`. Nessun egui.
- `src/widgets/badges.rs`: disegna un `VersionBadge`.

## Cookbook

- C0043: album di tutte le schermate e scene nuove
- C0046: righe cliccabili ed etichette che vanno a capo intere
- C0047: pagina a tutta finestra delle impostazioni e prova dell'elenco tagliato
- C0053: controllo dello stile su tutto `src/`
- C0058: immagini prima e dopo affiancate
- C0060: rifare le immagini approvate della 2.5
- C0002: finestra delle versioni ancora in caricamento, senza rete

## Research

- R0-003: esame dell'interfaccia per la generazione 2 (badge, filtro, configurazione)
- R0-006: contenuto del gist, 53 lingue di AIOStreams, marchi
- R2.6-001: campi dell'oggetto `aiostreams`, valori possibili, origine dei dati
- R2.6-002: valori di `mediaInfoQuality`; stessi campi nella versione pubblicata v2.39.4
- R2.6-003: revisione di `badges.rs` e `badge_prefs.rs` di Antigravity
- R2.6-004: finestra delle versioni, impostazioni, componenti, test, scene
- R2.6-005: da dove viene ogni dato di una versione, lingue riconosciute
- R2.6-006: misure e colori degli SVG del gist (19 su 24 letti)

## Developer decides

- Dove mettere il "?": consiglio su lingue, sottotitoli e canali, ogni volta che AIOStreams non ha letto davvero il file. Conseguenza: alcune versioni oggi in verde mostreranno il "?", perché quel verde non era una verifica.
- Badge "In libreria" del gist: consiglio di lasciarlo fuori, perché AIOStreams non dice all'app quali versioni sono nella libreria.

## Triage

- I20: T4 -- `badges.rs` di Antigravity è la base del disegno, adattata allo stile dell'app
- I25: T6 -- `badge_prefs.rs` è la base della scelta dei gruppi
- I28: T5 -- collegamento nella finestra delle versioni; lingue in T1, "?" in T2 e T3, confronto col gist in T4
- P2.5-1: postpone: 2.9 -- le cartelle di prova restano; provare le tre fonti della ricerca può farlo solo lui, ed è già nella 1.4.0. La 2.9 è la fase delle prove sull'istanza vera

## Tasks

- T1 | done | title: Tutte le lingue: riconoscere le 53 voci di AIOStreams con un codice e un testo per il badge | coder: opencode-go/deepseek | files: src/languages.rs, src/lib.rs, src/aiostreams.rs, src/ui.rs, tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.6-005, R2.6-003, R0-006 | done-when: un test passa tutte le 53 voci di AIOStreams e ognuna, tranne "Unknown", ha il testo giusto per il badge, senza sigle inventate dalle prime tre lettere; PT-BR e Latino hanno un testo proprio, ma per la scelta della traccia nel player valgono ancora PT ed ES; i codici delle 25 lingue di oggi non cambiano; il titolo riconosce anche le lingue nuove dal nome intero e nessun test sui falsi positivi è indebolito
  note: tabella e casi elencati, provati da un test: lavoro adatto al coder esterno. Unica tabella in `src/languages.rs`; `normalize_lang_code`, `detect_languages` e l'elenco dei sottotitoli dal titolo (`versions_view.rs:479`) la usano. Per le lingue nuove il titolo cerca solo il nome intero, in inglese e italiano: sigle come "PER", "BEN", "MAR", "EST" sono parole comuni. Il giapponese nel codice dell'app resta JA; il testo del badge segue `jap.svg` del gist, che R2.6-006 non è riuscito a leggere.
- T2 | done | title: Dati delle versioni: leggere sorgente, edizione, servizio, tag video e audio, e se il file è stato letto davvero | coder: opencode-go/deepseek | deps: T1 | files: src/types.rs, src/aiostreams.rs, src/mock_jellyfin.rs, src/ui/screens.rs, tests/jellyfin_metadata_test.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.6-001, R2.6-002, R2.6-005 | done-when: `StreamVersion` conserva `quality`, `editions`, `service`, tutti i `visualTags` e `audioTags` e il valore di `mediaInfoQuality`; un test per ciascun valore di `mediaInfoQuality`, per il campo assente e per l'oggetto assente dice se lingue, sottotitoli e canali sono certi o dedotti secondo la regola del piano; DV e HDR10 insieme si conservano entrambi; un elenco salvato da una versione precedente si legge ancora; a schermo non cambia nulla
  note: campi e valori già scritti nel piano, provati con risposte finte: coder esterno. Nessun dato di oggi cambia significato per chi già lo usa (versione ricordata, preparazione in anticipo, `server_cached`). Il server finto Jellyfin manda versioni con i tre valori di `mediaInfoQuality` e con più lingue.
- T3 | done | title: Elenco dei badge: decidere in un solo posto quali badge ha una versione, separato dal disegno | coder: opencode-go/deepseek | deps: T2 | files: src/version_badges.rs, src/lib.rs, src/ui.rs, src/ui/versions_view.rs, src/ui/tests/versions_window.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.6-005, R2.6-004, R2.6-001, T1, T2 | done-when: una funzione senza egui dà i badge di una versione in ordine, con gruppo e segno "dedotto", e la finestra delle versioni la usa disegnando ancora con le etichette di oggi; ci sono un test per ogni gruppo e i test di oggi su falsi positivi, sottotitoli "+N" e titoli su più righe, con lo stesso significato; il filtro trova una versione scrivendo il testo di uno qualunque dei suoi badge, anche con "?" o di un gruppo nascosto, e trova ancora tutto ciò che trova oggi
  note: spostamento di codice coperto da test: coder esterno, in due consegne (funzione con i test, poi finestra e filtro). `quality` di AIOStreams vince sul titolo per la sorgente. Le edizioni arrivano come testo libero: si riconoscono Extended, Director, Final Cut, Remaster, Unrated, le altre si ignorano. Valori "Unknown", "SDR", "10bit", "AI", "Upscaled" non diventano badge.
- T4 | done | title: Disegno dei badge: rifare con forme e testo lo stile del gist, leggibile su un monitor | coder: opencode-go/deepseek | deps: T3 | files: src/widgets/badges.rs, src/widgets.rs, src/theme.rs, src/widgets/, src/ui/screens.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.6-006, R2.6-003, T3, phase-ends/phase-2.5/tasks/T9.md | done-when: esiste un componente che disegna ogni tipo di badge dell'elenco di T3, certo e dedotto, con colori e misure di `theme.rs`; una scena nuova dell'album li mostra tutti insieme e l'esperto l'ha guardata accanto alle immagini del gist a 1240x760 e 900x560, scrivendo nel riassunto le differenze volute; ogni testo si legge al 100%; un badge non si spezza mai su due righe dell'elenco e quello più largo della riga si accorcia; il controllo dello stile passa
  note: le misure le decide l'esperto e le scrive nel brief, il coder esterno le trascrive e scrive i test. Due consegne: icone con lingue, sottotitoli e canali; poi gli altri. I cinque SVG non letti in R2.6-006 (jap, truehd, uhd, webdl, webrip) si leggono con un retriever prima del disegno; se uno non si apre, vale il disegno di Antigravity, che lo sviluppatore ha già visto ("ora vanno bene"). Misure dei testi arrotondate ai pixel come `tag`. Le immagini del gist restano in `.run/2.6/`.
- T5 | done | title: Finestra delle versioni: mostrare i badge nuovi e non scrivere più "0 versioni" mentre cerca | coder: opencode-go/deepseek | deps: T4 | files: src/ui/versions_view.rs, src/theme.rs, src/ui.rs, src/ui/screens.rs, src/ui/tests/versions_window.rs | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.6-004, T3, T4, phase-ends/phase-2.5/tasks/T5.md | done-when: le righe usano i badge nuovi e dei rettangoli verdi, gialli e colorati non resta nulla, nemmeno in `theme.rs`; lingue, sottotitoli e canali dedotti hanno il "?" e quelli certi no, con un test; clic sulla riga, "Copia", versione in uso, "Ultima versione" e apertura sulla versione ricordata funzionano come oggi; durante la ricerca non compare "0 versioni", con un test che prima falliva; disegnare un elenco di 100 versioni non costa più di prima, misurato
  note: collegamento piccolo con test già esistenti: coder esterno. Le scene finte ricevono versioni realistiche: otto lingue con "+N" nei sottotitoli, una versione tutta dedotta, DV con HDR10, un'edizione, CAM. L'immagine "prima" si fa dal commit di partenza della fase, come dice C0060.
- T6 | done | title: Sezione Badge nelle impostazioni: scegliere per gruppi quali badge vedere, con anteprima e scelta iniziale asciutta | coder: opencode-go/deepseek | deps: T5 | files: src/version_badges.rs, src/types.rs, src/config.rs, src/ui.rs, src/ui/settings_view.rs, src/ui/versions_view.rs, src/ui/screens.rs, src/ui/tests/settings_page.rs, tests/ | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R2.6-004, R2.6-003, T3, T5, phase-ends/phase-2.5/tasks/T3.md, phase-ends/phase-2.5/tasks/T24.md | done-when: in Impostazioni, sotto "Aspetto e stile", la sezione Badge ha dieci caselle, i pulsanti "Scelta iniziale" e "Mostra tutti" e una riga d'esempio che cambia subito; la finestra delle versioni rispetta la scelta, che resta alla riapertura; di partenza sono accesi Lingue, Sottotitoli, Risoluzione, HDR e Dimensione, anche per chi aggiorna; una configurazione vecchia, o con un gruppo mancante, si carica senza perdere altro; scrivere nel filtro un badge nascosto trova ancora la versione; a 900x560 la sezione scorre fino in fondo
  note: stesso schema della scelta della fonte di ricerca (T24 della 2.5), con modello pronto: coder esterno, in due consegne (preferenze salvate, poi sezione). `BadgePrefs` con `#[serde(default)]` sulla struttura intera. Dieci caselle comuni, nessun controllo nuovo; una riga dice che i badge nascosti valgono per il filtro. Se tutti i gruppi sono spenti la riga della versione non lascia uno spazio vuoto. La 2.7 aggiungerà qui la casella delle etichette sui poster: non anticiparla.
- T7 | done | title: Prova completa ed exe di prova: guardare ogni schermata toccata e farla vedere allo sviluppatore | coder: opencode-go/deepseek | deps: T6 | files: src/, README.md, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: T4, T5, T6, phase-ends/phase-2.5/tasks/T24.md | review: yes | done-when: `cargo test` è verde; nell'album cambiano solo le scene delle versioni e delle impostazioni, e di queste ci sono immagini prima e dopo affiancate in `.run/2.6/confronto/`, guardate dall'esperto; `target/trial-2.6/release/streamfast.exe` passa `--smoke-test` con cartelle di appoggio vuote e le exe precedenti sono intatte; il riassunto ha al massimo cinque prove brevi per la sua istanza; lo sviluppatore ha visto badge e scelta iniziale e ha risposto
  note: il coder serve solo per correggere ciò che stona. Unica sosta della fase. Le prove: elenco di un film che conosce, una versione col "?" e una senza, accendere e spegnere un gruppo, filtro su un badge nascosto, riapertura. Se quasi tutte le versioni della sua istanza hanno il "?", è il dato di AIOStreams e non un difetto: glielo si dice prima. Le sue osservazioni si applicano qui, con l'immagine rifatta.
- T8 | done | title: Phase cleanup: move what the repo still needs out of .run/2.6/ | coder: none | deps: T7 | done-when: ciò che serve ancora da `.run/2.6/` è al suo posto nel repo; nessuna immagine delle schermate o del gist è seguita da git; le tecniche nuove sono nel cookbook e C0060 dice come rifare i badge approvati; la riga verde e gialla di `docs/PRE_PA3_STATE.md` rimanda alla regola del "?"; le cartelle `target/trial*` sono intatte

## Risks

- Sulla sua istanza `mediaInfoQuality` potrebbe mancare quasi sempre e i "?" essere tantissimi. Gli agenti non possono provarlo: si vede solo a T7. Se dà fastidio, la regola sta in un punto solo (T2) e si allenta lì.
- I nomi dei campi vengono dal codice pubblico di AIOStreams (ramo principale e v2.39.4), non da una risposta vera. Un campo assente non deve dare errore né togliere badge che oggi si vedono.
- I valori di `editions` non sono stati trovati (R2.6-002): T3 riconosce le parole del gist e ignora il resto.
- Cambiare i codici delle lingue può rompere la scelta della traccia nel player: T1 tiene fermi i 25 di oggi, e `find_matching_track_id` ha i suoi test.
- Testi piccoli su due righe: rischio principale dell'aspetto. T4 può passare a una riga sola.
- Con "Servizio" spento di partenza sparisce anche "Cache", che oggi si vede. È nella scelta più asciutta approvata per la generazione; a T7 si chiede se la rivuole accesa.
- `test_mpv_ended_replay_and_edge_regressions` è fallito due volte nella 2.5 senza causa nota (R123): se ricapita da solo si ripete la prova e si annota, non si corregge qui.

## Changes
- 2026-12-31 router: T1 next -> done
- 2026-12-31 router: T2 next -> done
- 2026-12-31 router: T3 next -> done
- 2026-12-31 router: T4 next -> done
- 2026-12-31 router: T5 next -> done
- 2026-12-31 router: T6 next -> done
- 2026-12-31 router: T7 next -> done
- 2026-12-31 router: T8 next -> done
