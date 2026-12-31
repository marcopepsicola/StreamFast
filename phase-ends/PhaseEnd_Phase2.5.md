# PhaseEnd — Phase 2.5: Stile ovunque: portare ogni altra schermata allo stile della nuova Home, impostazioni a tutta finestra (implements Gen 2.5)
Approved: 2026-12-30 | Closed: 2026-12-31 | Planner: claude-sonnet-5-6/medium | Tasks: 24 done, 0 superseded

## Milestone
Milestone: girando per tutta l'app non si trova più nessuna schermata, finestra o pulsante con la grafica vecchia, e le impostazioni usano tutta la finestra senza tagliare l'elenco; lo sviluppatore lo controlla con l'exe di prova sulla propria istanza
Confirmed by the developer at the close.

## Tasks
- T1 — Album delle schermate: fotografare da sola ogni schermata dell'app, prima di cambiarla | Done: one command writes 70 pictures, 35 scenes at 1240x760 and 900x560; today's are in the phase scratch, folder `prima`, and were looked at one by one. Summary: L'app ora sa fotografare da sola tutte le sue schermate, con dati e server finti, in circa un minuto e mezzo. Due giri danno immagini identiche, quindi dopo ogni modifica si vede con certezza che cosa è cambiato e che cosa no. Nell'app normale non cambia nulla: l'album esiste solo quando lo si chiede in compilazione. | commit: f64e6a5 | tasks/T1.md | logs/T1.md
- T2 — Controlli comuni: creare caselle, tendine, campi, righe, voci di menu ed etichette nello stile approvato | Done: every missing shared control exists in `src/widgets/`, tested; one test finds style written by hand anywhere in `src/`. 640 tests pass. Summary: Ora ci sono tutti i controlli che servono per rifare le schermate vecchie: casella, tendina, cursore, campi anche per la password, voci della barra laterale, righe cliccabili, voci di menu, etichette e la riga di caricamento. Le schermate non li usano ancora, quindi nell'app non cambia nulla. La tendina scorre quando le voci non ci stanno e resta sempre dentro la finestra. Un nuovo test segnala chi scrive colori, angoli, misure di testo o controlli fuori dai file dello stile. | commit: 0fcdfc6 | tasks/T2.md | logs/T2.md
- T3 — Impostazioni a tutta finestra: stessa barra laterale di oggi, elenchi interi che scorrono, controlli nuovi | Done: the settings are an opaque page over the whole window, with lists that use its full height, in the approved style. 648 tests pass. Summary: Le impostazioni ora occupano tutta la finestra, con la stessa barra a sinistra e le stesse otto sezioni, voci e testi di prima. L'elenco dei cataloghi arriva fino in fondo alla finestra invece di fermarsi a metà. Chiudendo, con Esc o con la X, si ritrova la pagina dove la si era lasciata. Se è aperta una tendina, il primo Esc chiude solo quella. | commit: 9c8d186 | tasks/T3.md | logs/T3.md
- T4 — Scheda del titolo: rifare testata, trama, stagioni, episodi e titoli simili nello stile della Home | Done: the sheet of films and series uses only shared controls and values, with round corners and no border at rest. 662 tests pass. Summary: La scheda di film e serie ha ora lo stile della Home: angoli smussati sulla finestra, sull'immagine in testa e su quelle degli episodi, nessun bordo. Gli episodi sono righe che si accendono per intero passando il mouse. Riproduci, stagioni, episodi, "mostra altri", titoli simili, Esc e clic fuori fanno le stesse cose di prima. L'ho guardata con immagini finte a finestra normale e piccola, non con la tua istanza. | commit: 7a7d9da | tasks/T4.md | logs/T4.md
- T5 — Finestra delle versioni: elenco pulito senza riquadri, filtro e pulsanti nuovi, badge con angoli smussati | Done: the versions window uses only shared controls and values, no box or border; badges have round corners and their colours in the theme. 673 tests pass. Summary: La finestra delle versioni ha ora lo stile della Home: righe senza riquadri che si accendono al passaggio del mouse, filtro con la lente e "Aggiorna" accanto. La versione in uso ha un fondo più chiaro e il play su un disco bianco; l'ultima usata ha lo stesso fondo e l'etichetta "Ultima versione", ora bianca e non più rossa. I badge hanno gli stessi testi, lo stesso verde e lo stesso giallo. La finestra non cambia più altezza quando arrivano le versioni. L'ho guardata con dati finti, non con la tua istanza. | commit: 2a67c65 | tasks/T5.md | logs/T5.md
- T6 — Film, Serie, ricerca e catalogo aperto: titoli, messaggi, menu col tasto destro e barra di scorrimento | Done: one look for page titles and messages on every list page; the open catalog's scroll bar touches no poster; the right-click menu uses the shared entries. 679 tests pass. Summary: Film, Serie e ricerca hanno ora lo stesso titolo grande delle impostazioni. Caricamento, errori ed elenchi vuoti sono ovunque una riga allineata a sinistra, sotto il titolo, e la pagina non si sposta quando compaiono o spariscono. Il catalogo aperto ha la stessa cornice delle altre finestre e la barra di scorrimento sta nel margine, fuori dalle locandine. Il menu col tasto destro ha le stesse voci, più comode da cliccare. L'ho guardato con dati finti, non con la tua istanza. | commit: 211fbc5 | tasks/T6.md | logs/T6.md
- T7 — Accesso, profili e tendina del profilo: portarli allo stile nuovo con le stesse funzioni | Done: login, profile choice and profile drop-down use only shared components and values, with the same functions; "Connetti" stays visible at 900x560 with a long error and the update banner. 688 tests pass. Summary: L'accesso è ora una colonna semplice sul fondo della pagina, senza riquadro né rosso. L'errore compare sotto i pulsanti, così "Connetti" resta visibile anche nella finestra più piccola con un messaggio lungo. I profili hanno immagini smussate e un bordo solo al passaggio del mouse o con la tastiera. La tendina ha le voci comuni e il profilo attivo segnato; con tanti profili scorre solo il loro elenco. L'ho guardato con dati finti, non con la tua istanza. | commit: 77d9bb7 | tasks/T7.md | logs/T7.md
- T8 — Comandi del player: cambiare solo l'aspetto di icone, barra, tendine, errore e schermata di avvio | Done: every player control, the error box and the start screen use shared icons, components and values; same actions as before. 702 tests pass. Summary: I comandi del player hanno ora lo stile della Home: icone chiare, rosso solo sulla barra del video, tendine e pulsanti leggeri sopra l'immagine. L'errore sta in un riquadro scuro con i pulsanti centrati, perché prima sul video non si leggeva. Un test clicca ogni comando ed è passato identico prima e dopo il cambiamento. Li ho guardati sopra un video vero con libmpv, anche nella finestra più piccola. | commit: f92a37e | tasks/T8.md | logs/T8.md
- T9 — Controllo finale dello stile: nessun colore, angolo o pulsante fuori dai componenti comuni | Done: the style check and the icon check read all of `src/` except test code; every allowed line has its reason beside it. 708 tests pass. Summary: Il controllo dello stile ora legge tutto il codice dell'app, compresi i componenti comuni che prima saltava. Le 31 righe ammesse, tutte nei componenti, hanno il motivo scritto accanto. Ho messo apposta un colore, un angolo, un pulsante e un carattere usato come icona in una schermata: i test li hanno segnalati tutti. Sono sparite le ultime parti grafiche che nell'app non usava più nessuno; l'aspetto non dovrebbe cambiare, ma non ho rifatto le immagini. | commit: a01611c | tasks/T9.md | logs/T9.md
- T10 — Confronto prima e dopo: guardare ogni schermata e mostrarle allo sviluppatore | Done: 70 side by side pictures, 35 scenes at two sizes, all looked at; two flaws of the title sheet corrected; the Home is unchanged. The developer's answer is missing. Summary: Ho messo ogni schermata di prima accanto a quella di adesso, in finestra normale e piccola, e le ho guardate tutte. Ho corretto due cose nella scheda del titolo: la X per chiudere ora resta sempre visibile anche quando si scorre, e il logo non è più attaccato a "Riproduci". La Home è rimasta uguale a quella approvata. Le immagini usano dati finti e un video finto. | commit: 36cbf9d | tasks/T10.md | logs/T10.md
- T11 — Correzioni e prova completa: applicare le sue osservazioni, misurare e preparare l'exe | Done: `C:\Users\97pap\Desktop\StreamFast\target\trial-2.5\release\streamfast.exe` passes `--smoke-test` with libmpv inside; 838 tests pass twice in a row; no measurable slowdown since the start of the phase. Summary: Hai approvato le schermate senza chiedere modifiche, quindi l'aspetto non è cambiato. L'exe di prova della 2.5 è pronto e la nuova grafica non rallenta l'app in modo misurabile. Un test automatico ogni tanto falliva perché non aspettava una risposta del server finto: è corretto, l'app non aveva difetti lì. Tutto è provato con dati finti, quindi con la tua istanza lo provi tu per primo. | commit: d8b0530 | tasks/T11.md | logs/T11.md
- T12 — Phase cleanup: move what the repo still needs out of .run/2.5/ | Done: nothing in the phase scratch is needed any more; the approved pictures of every screen can be rebuilt from the repo Summary: No file had to move: the code, the documents and the cookbook do not depend on the phase's temporary folder. The one thing missing was how to get the approved pictures back once that folder is deleted, so I took them again from today's code, found all 70 identical to the approved ones, and wrote down how. No screen picture is in the repo and the trial versions are untouched. | commit: 9c9a827 | tasks/T12.md | logs/T12.md
- T13 — Prove mute: i test del player non fanno più sentire bip | Done: `cargo test` makes no sound: the player tests that play the beep files use mpv's null audio output; 605 passed, 0 failed. Summary: Le prove del player non fanno più sentire i bip. Il video e l'audio vengono riprodotti come prima, ma durante quelle prove il suono va a un'uscita finta invece che alle casse. L'app non è stata toccata e nessuna prova è stata tolta o resa più facile. | commit: 539c2a3 | tasks/T13.md | logs/T13.md
- T14 — Flussi pronti dalla scheda: versioni cercate e primo flusso preparato prima di premere Riproduci | Done: opening a sheet asks for its versions at once and prepares one stream on the server; near the end of an episode the next one is prepared; a check box turns it off. Summary: Aprendo la scheda di un film, o di una serie sull'episodio a cui si è arrivati, l'app cerca subito le versioni e fa preparare al server un solo flusso, senza scaricare il video. Negli ultimi minuti di un episodio fa lo stesso con il successivo. Passando in fretta da una scheda all'altra si prepara solo quella su cui ci si ferma, entro limiti più bassi di quelli dei servizi. Si spegne in Impostazioni, Riproduzione. Non è stato provato sull'istanza vera. | commit: 5dadb3d | tasks/T14.md | logs/T14.md
- T15 — Scheda delle serie: aprirsi sulla stagione e sull'episodio a cui si è arrivati, con gli episodi subito | Done: a series sheet opens on the season reached with the episode to resume (or the next one) highlighted; seasons and episodes seen once are drawn from disk and refreshed in the background. Summary: Aprendo una serie già iniziata, anche dal poster, la scheda mostra la stagione giusta e mette in evidenza l'episodio da riprendere, o il successivo se quello è finito, anche quando è nella stagione dopo. Una serie mai vista si apre sulla prima stagione. Gli episodi già caricati una volta compaiono subito dal disco e si aggiornano in sottofondo. Una stagione scelta a mano o un episodio cliccato non vengono più cambiati da risposte in ritardo. | commit: e5b9069 | tasks/T15.md | logs/T15.md
- T16 — Avvio istantaneo: profili e Home subito da ciò che è salvato sul PC, poi aggiornati | Done: at reopening the profile choice and the Home are drawn from disk without the network, then refreshed; what is under the mouse stays still. Summary: Alla riapertura la scelta del profilo compare subito e, dopo il clic, la Home con righe e locandine compare in 36 millesimi di secondo invece di 282, misurati con il server finto. I dati freschi arrivano in sottofondo: la riga sotto il mouse aspetta che il mouse si sposti. Se la rete manca, la Home salvata resta visibile e l'app riprova da sola. | commit: 45b3af6 | tasks/T16.md | logs/T16.md
- T17 — Ricerca istantanea sui cataloghi: risultati a ogni lettera, senza schermata di attesa | Done: every letter shows local titles in the same frame; answers of the instance join at the end, catalog by catalog; index on disk per profile. Summary: Scrivendo nella ricerca i titoli già conosciuti compaiono subito, prima quelli che iniziano con il testo e poi quelli che lo contengono. I titoli trovati dall'istanza si aggiungono in fondo appena arrivano, senza svuotare la pagina né spostare le locandine. L'elenco dei titoli resta sul PC, diverso per ogni profilo e senza chiavi, e le ricerche già fatte ricompaiono subito. | commit: 52f043b | tasks/T17.md | logs/T17.md
- T18 — Misure adattate allo schermo | Done: posters are at least 212x318 and grow with the window (240 wide at 1920, 320 at 2560); film and series sheet, open catalog and requested pictures grow too. Summary: Le locandine non sono mai più piccole della 1.3.0 e crescono con la finestra: su 2560x1440 una riga ne mostra circa sette grandi invece di dodici piccole. Le schede di film e serie occupano poco più di metà della larghezza e il 90% dell'altezza, con testata, logo e immagini degli episodi in proporzione. Le locandine si chiedono al server più larghe, così restano nitide. | commit: 39b6d39 | tasks/T18.md | logs/T18.md
- T19 — Correzioni dalle sue prove | Done: removal entries only when they apply, every Continue card removable, card lit under its menu, progress bar only in the Continue row, no top bar spinner on the profile choice. Summary: Le voci per togliere dai preferiti o il voto compaiono solo quando servono, in fondo al menu: l'app lo chiede al server per il profilo in uso quando si apre il menu. Ogni titolo in Continua a guardare si può togliere da lì, anche se visto per pochi istanti, e la scheda resta evidenziata mentre il menu è aperto. La barra di avanzamento resta solo in quella riga e la rotellina non c'è più nella scelta del profilo. | commit: 6092473 | tasks/T19.md | logs/T19.md
- T20 — Avvio del video: scoprire perché sull'istanza vera la preparazione dalla scheda non fa partire prima, e correggere | Done: versions behind AIOStreams' proxy or with an add-on's own address are now prepared too; builds with `timing-log` write the time of each step from sheet to first picture. Summary: L'app preparava solo i video con l'indirizzo di riproduzione di AIOStreams e scartava in silenzio quelli che passano dal suo proxy o da un addon esterno. Ora prepara anche questi, sempre uno solo e solo se segnato pronto. Se fosse questa la causa sulla sua istanza non è ancora provato: l'exe di prova scriverà un registro dei tempi, senza indirizzi né titoli, che lo dirà. | commit: 6a2b430 | tasks/T20.md | logs/T20.md
- T21 — Exe di prova dopo le correzioni | Done: `C:\Users\97pap\Desktop\StreamFast\target\trial-2.5b\release\streamfast.exe` passes `--smoke-test` with libmpv inside; 928 tests pass. Summary: Il nuovo exe di prova con tutte le correzioni è pronto e si avvia da solo, anche con le cartelle vuote. Le exe precedenti e la tua cartella di StreamFast non sono state toccate. Le correzioni sono provate solo con server finti: con la tua istanza le provi tu per primo. | commit: - | tasks/T21.md | logs/T21.md
- T22 — Ricerca istantanea su TMDB: trovare mentre scrive anche i titoli mai visti, con filtri propri | Done: while typing, titles found on TMDB join below the local ones, open through AIOStreams with a computed id, and pass four filters that Impostazioni, Esplorazione can switch off. Summary: Mentre scrivi, sotto i risultati già noti compaiono anche i titoli trovati su TMDB, senza spostare nulla e senza doppioni. Con server finti il primo titolo arriva dopo 0,25 secondi invece di 1,5. Quattro filtri accesi di partenza tolgono lingue indiane, titoli poco conosciuti, non ancora usciti e film mai usciti in Italia. Che questi titoli si aprano e partano è verificato sul codice di AIOStreams e con server finti, non ancora sulla sua istanza. | commit: 7697b76 | tasks/T22.md | logs/T22.md
- T23 — Filtri della ricerca personalizzabili dalle Impostazioni | Done: Impostazioni, Esplorazione lets the user choose every value of the TMDB filters; `C:\Users\97pap\Desktop\StreamFast\target\trial-2.5c\release\streamfast.exe` passes `--smoke-test`; 937 tests pass. Summary: In Impostazioni, Esplorazione si scelgono voto medio, numero di voti, popolarità, anni, lingue e generi da escludere, oltre ai titoli non usciti e ai film mai usciti in Italia. Di partenza i risultati sono quelli di oggi, e un pulsante riporta tutto lì. Ogni scelta aggiorna subito la ricerca aperta, resta salvata e non tocca i titoli dei cataloghi. È provato con server finti, non con il vero TMDB. | commit: 21655ca | tasks/T23.md | logs/T23.md
- T24 — Scelta della fonte di ricerca: solo TMDB, solo AIOStreams o entrambi | Done: Impostazioni, Esplorazione has "Fonte della ricerca"; `C:\Users\97pap\Desktop\StreamFast\target\trial-2.5d\release\streamfast.exe` passes `--smoke-test`; 944 tests pass. Summary: In Impostazioni, Esplorazione si sceglie dove cercare: Entrambi (come oggi), Solo TMDB o Solo AIOStreams. La ricerca aperta si aggiorna subito e la scelta resta salvata. Senza una chiave TMDB utilizzabile la pagina lo dice e la ricerca usa AIOStreams. È provato con server finti, non con il vero TMDB né con l'istanza vera. | commit: ab1f317 | tasks/T24.md | logs/T24.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0043 | Album of every app screen: before and after pictures, new scenes, repeatable screenshots | ui,egui,screenshot,verify,test | 2026-12-30 | 2.5/T1 | -
C0044 | Play files with sound in the player tests without being heard | test,libmpv,audio | 2026-12-30 | 2.5/T13 | -
C0045 | Restyle egui check box, slider and drop-down: list height, side, keyboard, disabled | ui,egui,widgets,combobox,slider,test | 2026-12-30 | 2.5/T2 | -
C0046 | Clickable rows with buttons inside, right-click menu width, tags that wrap whole | ui,egui,widgets,menu,layout,click | 2026-12-30 | 2.5/T2 | -
C0047 | Full-window page over the current one: columns, Esc with drop-downs, test of a cut list | ui,egui,layout,scroll,combobox,test | 2026-12-30 | 2.5/T3 | -
C0048 | Round window with scrolling contents: picture under the corners, scroll bar, row hover | ui,egui,scroll,rounding,image,screenshot | 2026-12-31 | 2.5/T4 | -
C0049 | Fixed-size window with window_frame, and list rows whose height comes from their text | ui,egui,area,layout,scroll,widgets | 2026-12-31 | 2.5/T5 | -
C0050 | Scroll bar beside a grid in window_frame, and messages that never move the page | ui,egui,scroll,window,layout,messages | 2026-12-31 | 2.5/T6 | -
C0051 | Form that keeps its button on a short window, centred rows, menu with a growing list | ui,egui,layout,form,menu,scroll,test | 2026-12-31 | 2.5/T7 | -
C0052 | Controls over the video: test on the old code first, bar track, steady digits, real libmpv pictures | ui,egui,player,libmpv,screenshot,test,text | 2026-12-31 | 2.5/T8 | -
C0053 | Style and icon checks over all of src: allowed lines with a reason, finding pub code only tests use | ui,egui,style-check,test,dead-code | 2026-12-31 | 2.5/T9 | -
C0054 | Local results at every letter, server answers join without moving cards | search,ui,cache,profiles,concurrency,secrets | 2026-12-31 | 2.5/T17 | -
C0055 | Home drawn from disk at start, refreshed without moving under the mouse | start,cache,ui,egui,scroll,profiles,secrets,test | 2026-12-31 | 2.5/T16 | -
C0056 | Series sheet opened on the episode reached, late answers never undo the user | series,seasons,episodes,cache,ui,concurrency,profiles,test | 2026-12-31 | 2.5/T15 | -
C0057 | Prepare a debrid stream ahead of Play within AIOStreams and TorBox limits | streams,aiostreams,torbox,http,rate-limit,test | 2026-12-31 | 2.5/T14 | -
C0058 | Side by side before and after pictures; album scenes overwritten by background answers; close button lost in a scrolled window | ui,egui,screenshot,verify,scroll | 2026-12-31 | 2.5/T10 | -
C0059 | A UI test that fails now and then: wait for every server message it asserts | test,flaky,race,ui,mock | 2026-12-31 | 2.5/T11 | -
C0060 | Rebuild the approved pictures of every 2.5 screen from the album | ui,egui,screenshot,verify | 2026-12-31 | 2.5/T12 | -
C0061 | Sizes that follow the window; album pictures at 1920x1080 and 2560x1440 | ui,egui,layout,posters,screenshot,test | 2026-12-31 | 2.5/T18 | -
C0062 | Right-click menu whose entries depend on a server answer; card lit under its own menu | ui,egui,menu,aiostreams,profile,test | 2026-12-31 | 2.5/T19 | -
C0063 | What preparing a stream really saves: mpv openings, seeks and address kinds | streams,mpv,aiostreams,timing,playback,debrid | 2026-12-31 | 2.5/T20 | -
C0064 | Titles found on TMDB while typing, opened by a computed AIOStreams id | search,tmdb,aiostreams,jellyfin,ids,filters,concurrency | 2026-12-31 | 2.5/T22 | -

## Research
R2.5-001 | plan | Title sheet, versions window, open catalog and list pages: map for the 2.5 restyle | ui, detail, versions, catalog, badges, scroll, restyle, phase-2.5 | retriever-code (partial hand-back) completed by pa-planner, who read the ranges below | 2026-12-30 | 29 lines
R2.5-002 | plan | Whole-app style check, and what Antigravity's pages preview is worth in 2.5 | ui, style-check, test, antigravity, settings, restyle, phase-2.5 | retriever-code (hand-back) with the planner's corrections | 2026-12-30 | 27 lines
R2.5-003 | phase 2.5 plan, player controls change look only. Map for Interfaces section and task split. Read-only. | Player controls restyle map (look-only, phase 2.5) | ui, player, restyle, phase-2.5, icons, widgets, libmpv, L1 | retriever-code | 2026-12-30 | 198 lines
R2.5-004 | phase 2.5 plan (style everywhere; settings as a full-window page, same sidebar, no new option). Read-only map of src/ui.rs and tests. | Settings, profiles, login, notices: map for the phase 2.5 restyle | ui, settings, profiles, login, notice, context-menu, restyle, phase-2.5 | retriever-code | 2026-12-30 | 256 lines
R2.5-005 | Identify title, channel, date, description and content of https://www.youtube.com/watch?v=jx9MbIg9XWw | YouTube jx9MbIg9XWw: what the video is about | youtube, video-identification, c++, ui-framework, out-of-scope-for-streamfast | retriever-web | 2026-12-30 | 35 lines
R2.5-006 | feasibility of running CRaulD/AIOStreams-AIOMux embedded, locally, no Docker, only while app is open | AIOStreams-AIOMux as an optional local instance inside a Rust/egui desktop app | aiostreams, aiomux, feasibility, license, node, local-server | retriever-web | 2026-12-31 | 55 lines
R2.5-007 | Viren070/AIOStreams (main) Jellyfin-compatible API questions for a desktop series sheet | AIOStreams Jellyfin API: Episodes UserData, NextUp, Resume, played threshold | aiostreams, jellyfin, userdata, nextup, resume, watch-state, played-threshold | retriever-web | 2026-12-31 | 52 lines
R2.5-008 | Read AIOStreams main source and TorBox docs to decide whether a player may resolve 1-2 stream links ahead on title open | AIOStreams playback, TorBox, Jellyfin and limits (official source) | aiostreams, torbox, stremthru, jellyfin, rate-limit, preload | retriever-web | 2026-12-31 | 61 lines
R2.5-009 | TorBox API limits, TorBox usage/fair-use rules, AIOStreams default rate limits, AIOStreams playback/precache behaviour (official sources only) | TorBox and AIOStreams rate limits, usage rules, and playback behaviour | torbox, aiostreams, rate-limit, playback, research | retriever-web | 2026-12-31 | 79 lines
R2.5-010 | AIOStreams Jellyfin-compatible API: UserData/IsFavorite presence, Likes/Rating writes, favourite listing, resume reset | AIOStreams Jellyfin API: favourites, ratings, resume (main branch) | aiostreams, jellyfin, userdata, favourites, rating, resume, external-source | retriever-web | 2026-12-31 | 44 lines
R2.5-011 | Read Viren070/AIOStreams source for the /jellyfin API (Item Id scheme, item lookup without catalog, provider-id search, stream resolution by tmdb: vs tt) | AIOStreams Jellyfin API: item Id encoding, lookup paths, stream resolution | aiostreams, jellyfin, item-id, tmdb, imdb, playbackinfo, source-read | retriever-web | 2026-12-31 | 55 lines
R2.5-012 | TMDB API v3 facts for a desktop client (search-as-you-type with client-side filters) | TMDB API v3 facts: search, release, external IDs, images, limits | tmdb, api-v3, search, release-dates, external-ids, images, rate-limits | retriever-web | 2026-12-31 | 86 lines

## Audit
- seed: median 28k, max 29k, n=23 (phase 2.5)
- previous phase 2.4: median 27k, growth 3.7%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 10284 bytes
- cookbook/INDEX.md: 9533 bytes
- rules/INDEX.md: 3253 bytes
### Carry audit — phase 2.5 (2026-12-30T20:15:56Z → open UTC, 1 sessions, 681 requests)
- beside 2.5: session fbda2996 $0.10 (64 turns), not attributed
- beside 2.5: session 1d207134 $0.15 (104 turns), not attributed
- beside 2.5: session 64fa84bc $0.04 (80 turns), not attributed
- beside 2.5: session 22ac576e $0.00 (13 turns), not attributed
- beside 2.5: session c1c14a10 $0.15 (104 turns), not attributed
- beside 2.5: session ba73353d $0.10 (88 turns), not attributed
- beside 2.5: session a69fc86a $0.02 (31 turns), not attributed
- beside 2.5: session da873f54 $0.12 (88 turns), not attributed
- beside 2.5: session afba2432 $0.11 (79 turns), not attributed
- beside 2.5: session 838bda1e $0.08 (73 turns), not attributed
- beside 2.5: session 93225aeb $0.16 (133 turns), not attributed
- beside 2.5: session bea00f70 $0.13 (100 turns), not attributed
- beside 2.5: session f1a5c225 $0.12 (102 turns), not attributed
- beside 2.5: session 427534b5 $0.13 (108 turns), not attributed
- beside 2.5: session 7ed4d76c $0.10 (88 turns), not attributed
- beside 2.5: session c3106c45 $0.06 (69 turns), not attributed
- beside 2.5: session 3a58da88 $0.02 (25 turns), not attributed
- beside 2.5: session ce64c844 $0.02 (27 turns), not attributed
- beside 2.5: session 17f3a7fc $0.07 (83 turns), not attributed
- beside 2.5: session c6e21e36 $0.07 (70 turns), not attributed
- beside 2.5: session 2a8e537d $0.11 (83 turns), not attributed
- beside 2.5: session e19425c7 $0.12 (127 turns), not attributed
- beside 2.5: session 58b51c1f $0.11 (79 turns), not attributed
- beside 2.5: session 25d2313e $0.08 (94 turns), not attributed
- beside 2.5: session 8ac60c09 $0.04 (67 turns), not attributed
- beside 2.5: session e5fb72c5 $0.13 (113 turns), not attributed
- beside 2.5: session 22af5207 $0.10 (94 turns), not attributed
- beside 2.5: session d5be2b3e $0.01 (32 turns), not attributed
- beside 2.5: session 82f0974f $0.03 (41 turns), not attributed
- beside 2.5: session 9ddc389d $0.06 (78 turns), not attributed
- beside 2.5: session 85d5cf95 $0.00 (13 turns), not attributed
- beside 2.5: session e9c140b9 $0.08 (80 turns), not attributed
- beside 2.5: session ef3156d1 $0.00 (19 turns), not attributed
- beside 2.5: session 57a0d4c4 $0.06 (79 turns), not attributed
- beside 2.5: session f1358ff9 $0.03 (50 turns), not attributed
- beside 2.5: session ba6dc0bf $0.04 (67 turns), not attributed
- beside 2.5: session aff983b4 $0.00 (15 turns), not attributed
- beside 2.5: session feeadaea $0.04 (65 turns), not attributed
- beside 2.5: session a2b39546 $0.08 (79 turns), not attributed
- beside 2.5: session f43ffb92 $0.02 (35 turns), not attributed
- beside 2.5: session febb1e7b $0.08 (56 turns), not attributed
- beside 2.5: session 194216b9 $0.02 (25 turns), not attributed
- beside 2.5: session 572cd55f $0.04 (29 turns), not attributed
- beside 2.5: session 0c265cf7 $0.09 (113 turns), not attributed
- beside 2.5: session 6fa42f27 $0.01 (24 turns), not attributed
- beside 2.5: session c3434a38 $0.03 (41 turns), not attributed
- beside 2.5: session 7429aaa2 $0.10 (91 turns), not attributed
- beside 2.5: session 70338a21 $0.07 (101 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 1.1M | 123 |
| ui.rs | 223.2k | 39 |
| aiostreams.rs | 96.4k | 27 |
| series_open.rs | 96.4k | 4 |
| theme.rs | 81.9k | 4 |
| image_timing.rs | 65.5k | 6 |
| d.txt | 64.0k | 3 |
| c1.diff | 63.6k | 2 |
| cache.rs | 59.5k | 8 |
| PHASE_PLAN.md | 50.1k | 3 |
| file (write) | chars | n |
|---|---|---|
| T2.c2.md | 8.9k | 1 |
| retriever-web-aiostreams-jellyfin-id-encoding-lookup.md | 8.7k | 1 |
| retriever-web-torbox-aiostreams-limits.md | 8.0k | 1 |
| retriever-web-tmdb-v3-search-release-facts.md | 7.6k | 1 |
| retriever-web-aiostreams-playback-torbox-jellyfin.md | 7.0k | 1 |
| retriever-web-aiostreams-jf-resume-nextup-userdata.md | 6.7k | 1 |
| retriever-web-aiomux-local-embed-feasibility.md | 5.5k | 1 |
| retriever-web-aiostreams-jf-favs-ratings-resume.md | 5.5k | 1 |
| result kind | chars | n |
|---|---|---|
| bash other | 5.0M | 457 |
| Read | 2.9M | 864 |
| Grep | 750.3k | 221 |
| tools/pa_ext.py | 473.3k | 91 |
| tools/plan_edit.py | 357.3k | 28 |
| other | 257.5k | 369 |
| run.sh | 214.8k | 115 |
| tools/cookbook_add.sh | 92.3k | 35 |
| Glob | 53.9k | 30 |
| tools/outline.py | 45.0k | 5 |
| MCP blocks (the) | 950 | 1 |
- spilled: 14 results, 530.1k chars on disk, 0 read whole
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,111 (n 23, prev 6,111) · retriever-digest 6,029 (n 2, prev 6,029) · retriever-web 4,523 (n 17, prev 4,523)
- outline credit: 61 outlines · 12 followed by a ranged read · 293.1k chars credited
- warm pings: 3 pings over 2 runs, 1 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0372 + relay $0.0000 + re-arm $0.0000 = $0.0372 vs rewrites replaced $0.7203, cheaper than one rewrite: yes, undelivered 0
- toasts by cause (waiting): question 0, review 1, replan 0, permission 0, input 16, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 244, relay 0, re-arm 31, other 1670, relay cost $0.0000
- retriever re-asks: 2 of 11 retriever briefs repeat a lookup of the same run
- noise: 78 lines 4.6k chars — usage: : 57 lines/3.4k, No such file or directory: 21 lines/1.3k
- price: read $0.17/Mtok · 1h write $6.69/Mtok · output $16.74/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 15042 chars, 681 requests (prev 257274 chars, 259 requests, growth -94.2%)
- flag: C:\Users\97pap\Desktop\StreamFast\src\ui.rs read 123× / 1078792 chars > audit.file_chars_flag
- flag: 2 tool-source reads by retriever-code, retriever-digest
  C:/Users/97pap/.claude/projects/C--Users-97pap-Desktop-StreamFast/ca9130d0-8600-46cb-9c2d-cbbacffb4818/tool-results/toolu_01Betmy1B93q8fnvCLkJ8mc7.txt  133 chars  retriever-digest
  C:/Users/97pap/.claude/projects/C--Users-97pap-Desktop-StreamFast/ca9130d0-8600-46cb-9c2d-cbbacffb4818/tool-results/toolu_01WhZr6fgUPbpCm7VaghpAXz.txt  133 chars  retriever-code

## Agent runs
- T8 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 225k | $3.335 | saved $3.86 | completed | parent ca9130d0
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 211k | $2.814 | saved - | pending_lock | parent ca9130d0
- T13 | pa-expert | expert | claude-opus-5-6 | low | ctx 88k | $0.886 | saved - | completed | parent ca9130d0
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 175k | $2.398 | saved - | completed | parent ca9130d0
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 154k | $1.966 | saved - | completed | parent ca9130d0
- T3 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 17k | $0.005 | saved - | completed | parent a484e584
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 204k | $2.610 | saved - | completed | parent ca9130d0
- T4 | retriever-code | retriever | claude-haiku-5-5 | medium | ctx 20k | $0.006 | saved - | completed | parent ca9130d0
- T4 | retriever-code | retriever | claude-haiku-5-5 | medium | ctx 16k | $0.004 | saved - | completed | parent ca9130d0
- T4 | retriever-code | retriever | claude-haiku-5-5 | medium | ctx 23k | $0.006 | saved - | completed | parent ca9130d0
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 160k | $1.821 | saved - | completed | parent ca9130d0
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 157k | $1.824 | saved - | completed | parent ca9130d0
- T6 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 24k | $0.010 | saved - | completed | parent a484e584
- T7 | pa-expert | expert | claude-opus-5-6 | low | ctx 176k | $1.989 | saved - | completed | parent ca9130d0
- T8 | pa-expert | expert | claude-opus-5-6 | low | ctx 214k | $2.766 | saved - | completed | parent ca9130d0
- T9 | pa-expert | expert | claude-opus-5-6 | low | ctx 144k | $1.699 | saved - | completed | parent ca9130d0
- T17 | pa-expert | expert | claude-opus-5-6 | low | ctx 150k | $2.001 | saved $0.14 | completed | parent ca9130d0
- T16 | pa-expert | expert | claude-opus-5-6 | low | ctx 303k | $5.052 | saved $0.29 | completed | parent ca9130d0
- T10 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 87k | $0.491 | saved - | completed | parent ca9130d0
- T15 | pa-expert | expert | claude-opus-5-6 | low | ctx 216k | $3.018 | saved $0.28 | completed | parent ca9130d0
- T15 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 25k | $0.011 | saved - | completed | parent a9d3449b
- T14 | pa-expert | expert | claude-opus-5-6 | low | ctx 204k | $2.906 | saved $0.42 | completed | parent ca9130d0
- T14 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 32k | $0.012 | saved - | completed | parent ac59fabb
- T14 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 32k | $0.012 | saved - | completed | parent ac59fabb
- T10 | pa-expert | expert | claude-opus-5-6[1m] | - | ctx - | - | saved $0.38 | pending_lock | parent ca9130d0
- T24 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 246k | $2.394 | saved - | running | parent ca9130d0
- T11 | pa-expert | expert | claude-opus-5-6 | low | ctx 94k | $1.262 | saved - | completed | parent ca9130d0
- T12 | pa-expert | expert | claude-opus-5-6 | low | ctx 70k | $0.629 | saved - | completed | parent ca9130d0
- T18 | pa-expert | expert | claude-opus-5-6 | low | ctx 200k | $2.577 | saved - | completed | parent ca9130d0
- T19 | pa-expert | expert | claude-opus-5-6 | low | ctx 169k | $2.058 | saved $0.36 | completed | parent ca9130d0
- T19 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 39k | $0.016 | saved - | completed | parent aae1af4d
- T20 | pa-expert | expert | claude-opus-5-6 | low | ctx 205k | $2.811 | saved - | completed | parent ca9130d0
- T22 | pa-expert | expert | claude-opus-5-6 | low | ctx 205k | $2.994 | saved $0.04 | completed | parent ca9130d0
- T22 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 25k | $0.010 | saved - | completed | parent ae69a9eb
- T22 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 38k | $0.014 | saved - | completed | parent ae69a9eb
- T21 | pa-expert | expert | claude-opus-5-6 | low | ctx 61k | $0.561 | saved - | completed | parent ca9130d0
- T23 | pa-expert | expert | claude-opus-5-6 | low | ctx 147k | $1.772 | saved - | completed | parent ca9130d0
- T24 | pa-expert | expert | claude-opus-5-6 | low | ctx 142k | $1.579 | saved - | completed | parent ca9130d0

## Discussions
- I30 | R91 Resto della velocità (tempi visibili, riapertura sull'ultima schermata, video preparato, 60 fps provati sul PC dello | deferred:gen3
- I31 | R92 Cataloghi generati dall'app da TMDB, righe "Perché hai visto" e "Potrebbero piacerti", ricerca TMDB in parallelo con | deferred:gen3
- I32 | R93 Prima di pianificare R92: provare se un titolo TMDB fuori dai cataloghi dell'istanza si riproduce, e quanta cronolog | deferred:gen3
- I33 | R95 Open source: GPL-3.0 (licenza libmpv da verificare), licenza Inter, README pubblico, repository nuovo e pulito con i | deferred:gen3
- I34 | R98 Esperimento "video di una versione, audio di un'altra" con spostamento manuale, se gli interessa -> Gen 3 | deferred:gen3
- I35 | R100 Sottotitoli cercati dall'app senza chiavi (addon OpenSubtitles di Stremio, uso da verificare), lingua, ritardo manu | deferred:gen3
- I36 | Temi stagionali automatici per data (Halloween, estate, Natale, autunno), disattivabili dalle Impostazioni: colori, neve | deferred:gen3

## Deferred
- from T24: keep `target/trial-2.5d/` with the older trial folders. The developer tries the three choices with an open search, then closes and reopens the app. (unconsumed)
- I30 (deferred:gen3): R91 Resto della velocità (tempi visibili, riapertura sull'ultima schermata, video preparato, 60 fps provati sul PC dello
- I31 (deferred:gen3): R92 Cataloghi generati dall'app da TMDB, righe "Perché hai visto" e "Potrebbero piacerti", ricerca TMDB in parallelo con
- I32 (deferred:gen3): R93 Prima di pianificare R92: provare se un titolo TMDB fuori dai cataloghi dell'istanza si riproduce, e quanta cronolog
- I33 (deferred:gen3): R95 Open source: GPL-3.0 (licenza libmpv da verificare), licenza Inter, README pubblico, repository nuovo e pulito con i
- I34 (deferred:gen3): R98 Esperimento "video di una versione, audio di un'altra" con spostamento manuale, se gli interessa -> Gen 3
- I35 (deferred:gen3): R100 Sottotitoli cercati dall'app senza chiavi (addon OpenSubtitles di Stremio, uso da verificare), lingua, ritardo manu
- I36 (deferred:gen3): Temi stagionali automatici per data (Halloween, estate, Natale, autunno), disattivabili dalle Impostazioni: colori, neve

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

## Plain-English Recap
Fase 2.5 (stile ovunque) chiusa su richiesta dello sviluppatore ("Ora non posso controllare chiudi la fase"). Tutte le schermate hanno lo stile della Home, approvato su 70 immagini prima e dopo; impostazioni a tutta finestra. Aggiunti in fase: ricerca istantanea, avvio con profili e Home da disco, serie che si apre sull'episodio raggiunto, un flusso preparato dalla scheda, locandine e schede che crescono con la finestra, correzioni a menu col tasto destro, Continua a guardare e barra di avanzamento, ricerca su TMDB con filtri personalizzabili e scelta della fonte. 944 test verdi. Lo sviluppatore ha provato sulla sua istanza l'exe 2.5b (sette prove OK). NON provati da lui: filtri personalizzabili (exe 2.5c) e scelta della fonte (exe 2.5d), coperti solo da server finti. Aperti: schede di Continua a guardare piccole in 2K; test player test_mpv_ended_replay_and_edge_regressions fallito a tratti; permessi run.sh e cat di DeepSeek senza risposta. Ha chiesto di pubblicare la release e iniziare la 2.6.
