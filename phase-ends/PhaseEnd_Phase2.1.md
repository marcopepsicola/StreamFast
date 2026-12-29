# PhaseEnd — Phase 2.1: Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, senza Live TV (implements Gen 2.1)
Approved: 2026-12-29 | Closed: 2026-12-29 | Planner: claude-sonnet-5-6/medium | Tasks: 9 done, 0 superseded

## Milestone
Milestone: scorrendo la Home compaiono tutti i cataloghi attivi in AIOStreams, senza Live TV, e l'app resta fluida mentre si caricano; lo sviluppatore lo controlla sulla propria istanza con i quattro punti del Context
Confirmed by the developer at the close.

## Tasks
- T1 — Cataloghi giusti: riconoscere Live TV, cataloghi misti e quelli che si aprono solo con un genere | Done: `Manifest.catalogs` holds only catalogs the app can open, in server order; `Manifest.search_catalogs` lists the Stremio ones that accept a text search. Summary: The app now recognises Live TV and the catalogs that open only with a genre, and leaves them out of its list. Catalogs holding both films and series are no longer treated as film catalogs. For Stremio servers it also keeps a separate list of the catalogs that can be searched, which the search will use later in this phase. Home still shows the first 6 catalogs: that limit goes away in a later task. | commit: 11d9b53 | tasks/T1.md | logs/T1.md
- T2 — Server finto: 36 cataloghi di tipo diverso, con uno lento e uno che fallisce a richiesta | Done: the mock server lists 36 showable catalogs with their own 24 titles each, plus one `tv`, one that requires a genre and one search-only; one is slow, one fails on request; it reports the peak of open catalog requests. Summary: The fake local server used by the demo and the tests now resembles a real account with many catalogs, instead of having only two. One catalog answers after two seconds and another one always fails, so the next tasks can prove that the Home copes with both. The failing one is present in the demo and in the tests, but not in the automatic startup check. The app itself still shows only the first 6 catalogs: that limit goes away in the next tasks. | commit: f11c3f8 | tasks/T2.md | logs/T2.md
- T3 — Home completa: caricare ogni riga quando sta per comparire, al massimo quattro alla volta | Done: the Home lists every catalog of the server in its order; the first 4 are asked when the list arrives, the others when within one screen of the view, never more than 4 requests open. Summary: The Home no longer stops at the first 6 catalogs: scrolling down, all of them appear. Each row is asked for shortly before it comes into view, at most four at a time, and until it arrives it shows its title over empty cards of the same size, so nothing moves when the titles come in. If the server fails for every catalog, one message is shown instead of a column of errors, and the others are still tried. Proven with the local mock server only, not on the real account, and nobody has looked at the window yet. | commit: 3b56d58 | tasks/T3.md | logs/T3.md
- T4 — Poster leggeri: scaricare e disegnare solo quelli in vista e liberare la memoria degli altri | Done: posters are asked and drawn only near the view, at most 6 downloads together and 400 in memory; `catalogs.json` is written on its own thread once loading is over. Summary: The app now downloads a poster only when its card is in view or about to be, on every page and window that shows cards. It keeps at most 400 posters in memory: older ones are dropped and come back when you scroll back to them. Rows far from the view are no longer drawn, and saving the catalog list no longer runs on the interface thread. Proven with automatic tests and the mock server only: nobody has yet looked at the scrolling, or tried the real account. | commit: 71c74b3 | tasks/T4.md | logs/T4.md
- T5 — Pagine Film e Serie: far arrivare i titoli di tutti i cataloghi mentre si scorre | Done: the Film and Serie pages ask their own catalogs, mixed ones included, as the end of the grid comes within one screen, up to the last one. Summary: Opening Film or Serie now loads titles without passing through the Home, and scrolling keeps bringing more until every catalog of that page has answered. New titles are added at the end, so those already shown stay where they are. A small indicator at the bottom shows only while more is loading, and "Nessun film disponibile" appears only once all the page's catalogs have answered. Proven with automatic tests and the mock server only: nobody has looked at the pages yet, or tried the real account. | commit: 2249d5f | tasks/T5.md | logs/T5.md
- T6 — Ricerca completa: interrogare tutti i cataloghi che la accettano, quattro alla volta | Done: on a Stremio address the search asks every catalog that accepts it and no other, at most 4 at a time per search, and lists titles in catalog order. Summary: The search used to stop at the first 6 catalogs of the Home, whether or not they accepted a search. Now it asks all the catalogs that do, including those that exist only for searching, and a catalog that fails no longer matters if others found something. The order of the results no longer depends on which catalog answers first. Proven with automatic tests and mock servers only, not on the real account. | commit: 445ea2a | tasks/T6.md | logs/T6.md
- T7 — Due ritocchi: tenere i titoli simili nel riquadro e centrare "Filtra versioni..." | Done: while the title sheet scrolls nothing is drawn past its top or bottom edge; the versions filter text, example or typed, is centred in height within 1 px. Summary: Similar titles used to stick out 3 pixels from the title sheet while scrolling; now they are cut exactly at its edge. The text in "Filtra versioni..." was 8 pixels too high and is now centred. In a very narrow window the similar titles also stuck out to the side: now fewer fit on each row. Proven by automatic tests that measure positions, not by looking at the real window. | commit: 4775c6d | tasks/T7.md | logs/T7.md
- T8 — Prova completa: verificare la Home con 36 cataloghi e costruire l'app da provare | Done: `cargo test` green (215); `C:\Users\97pap\Desktop\StreamFast\target\trial\release\streamfast.exe`, libmpv embedded, passes `--smoke-test` and stays open in `--mock-demo`. Summary: L'app con le novità di questa fase è pronta da provare. Si avvia da sola in una cartella vuota, fa partire un video di prova e la versione dimostrativa resta aperta senza errori. Tutto è stato verificato con server finti: sull'istanza vera può confermarlo solo lo sviluppatore, con i quattro punti qui sotto. | commit: - | tasks/T8.md | logs/T8.md
- T9 — Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.1/ | Done: nothing the project needs is left only in `.run/2.1/`; `assets/libmpv-2.dll` is absent; the trial exe is intact. Summary: Ho controllato la cartella temporanea della fase e non c'era nulla da spostare: contiene solo le istruzioni date ai coder e i log dei test. Le tecniche imparate erano già nel progetto. La copia di libmpv usata per costruire l'app era già stata tolta nel task precedente, e l'app da provare è ancora al suo posto. | commit: - | tasks/T9.md | logs/T9.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0010 | Test which catalogs the client keeps from a server list | test,http,catalogs,jellyfin,stremio,cache | 2026-12-29 | 2.1/T1 | -
C0011 | Measure simultaneous catalog requests, a slow and a failing catalog | test,http,catalogs,concurrency,errors | 2026-12-29 | 2.1/T2 | -
C0012 | Test which Home rows are asked while scrolling | test,ui,catalogs,scroll,egui | 2026-12-29 | 2.1/T3 | -
C0013 | Test which posters are asked, drawn and evicted while scrolling | test,ui,posters,scroll,memory,egui | 2026-12-29 | 2.1/T4 | -
C0014 | Keep a scrolled page still when something above it changes height | test,ui,egui,scroll,catalogs | 2026-12-29 | 2.1/T5 | -
C0015 | Test every address a search asks, and that a replaced search stops | test,ui,http,search,concurrency | 2026-12-29 | 2.1/T6 | -
C0016 | Test that a scrolling window draws nothing past its edges | test,ui,egui,scroll,clip | 2026-12-29 | 2.1/T7 | -

## Research
R0-001 | Gen 2 plan inputs (logos, landscape artwork, all Home catalogs without Live TV, missing TMDB key warning). | AIOStreams server: title logos, episode images, Home catalogs, Live TV, the user's TMDB key | aiostreams, jellyfin, logo, thumb, artwork, episode-still, home, catalogs, livetv, tmdb-key, gen2 | pa-planner | 2026-12-29 | 28 lines
R0-002 | Gen 2 plan inputs (title logos, landscape artwork, fast metadata, missing TMDB key warning, poster labels, update verification). Read-only. Scope src/, build.yml, Cargo.toml, Cargo.lock. | Gen 2 code map: endpoints, artwork, N+1, TMDB, watch progress, updater, mock | endpoints, artwork, tmdb, n-plus-one, watch-progress, updater, sha256, mock, gen2 | retriever-code | 2026-12-29 | 101 lines
R0-003 | gen 2 plan (visual redesign, painted icons, settings, version badges with chooser, translation). Read-only audit of src/ui.rs, src/config.rs, src/aiostreams.rs (and types.rs, updater.rs, player/ where needed). | Gen 2 UI audit: style, icons, settings, badges, filter, i18n, config | ui, egui, theme, icons, settings, badges, i18n, config, italian | retriever-code | 2026-12-29 | 94 lines
R0-004 | Gen 2 plan inputs (catalogs, logos and artwork, instant resume, crash-safe position). Read-only. Source at commit 39df573. | Gen 2 UI flow map: Home catalogs, hero, sheet, Continua a guardare, images, progress | ui, home, catalogs, hero, detail-sheet, continue-watching, images, progress, settings, gen2 | retriever-code | 2026-12-29 | 30 lines
R0-005 | generation 2 desktop client plan: logo art in banner/detail, landscape art and episode stills, instance user's own TMDB key | AIOStreams Jellyfin API, catalogs, TMDB key, TMDB artwork endpoints, AIOMetadata fields | aiostreams, jellyfin, tmdb, artwork, logo, aiometadata, partial | retriever-web | 2026-12-29 | 68 lines
R0-006 | Generation 2 plan for the Rust/egui app. Inventory the public gist marcopepsicola/18a6d717b348faebd9ffa0643e50d5ed, compare its languages with AIOStreams, and check licence and trademark terms for bundling. | AIOStreams badge gist: contents, languages, licence | aiostreams, badges, gist, svg, licence, trademark, languages | retriever-web | 2026-12-29 | 133 lines
R2.1-007 | Map src/ui.rs for phase 2.1 (all Home catalogs, lazy rows, concurrency cap, errors in row, Film/Serie reach, two layout fixes). Read-only. Tool budget exceeded at 23 calls; items marked NOT CHECKED are open. | Gen 2 phase 2.1 inputs: catalogs, browse rows, Film/Serie, search, sheet, filter field (src/ui.rs) | ui, catalogs, home, browse, lazy-load, concurrency, errors, cache, search, detail-sheet, layout, gen2, phase-2.1 | retriever-code | 2026-12-29 | 95 lines
R2.1-008 | Signatures, record shapes and file:line for the catalog path (aiostreams.rs, types.rs, cache.rs, mock_server.rs, fixtures.rs, tests/). Read-only. | StreamFast client layer: catalog fetch, search, cache, mock (phase 2.1 input) | aiostreams, catalogs, manifest, search, cache, mock, jellyfin, livetv, genreRequired, gen2, phase-2.1 | retriever-code | 2026-12-29 | 109 lines
R2.1-009 | Generic research on the open-source AIOStreams Jellyfin-compatible API (views, Items paging, search, rate limits) for a client that shows about 36 catalogs on Home. | AIOStreams Jellyfin API: views, paging, genreRequired, search, limits | aiostreams, jellyfin, views, genreRequired, pagination, search, rate-limit, cache | retriever-web | 2026-12-29 | 44 lines

## Audit
- seed: median 26k, max 26k, n=9 (phase 2.1)
- previous phase 1.4: median 26k, growth 1.6%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 8344 bytes
- cookbook/INDEX.md: 2245 bytes
- rules/INDEX.md: 3253 bytes
### Carry audit — phase 2.1 (2026-12-29T17:54:21Z → open UTC, 1 sessions, 125 requests)
- beside 2.1: session 4ad5d608 $0.02 (32 turns), not attributed
- beside 2.1: session 3bb7876b $0.02 (26 turns), not attributed
- beside 2.1: session d63d365b $0.00 (9 turns), not attributed
- beside 2.1: session 715a6e26 $0.05 (47 turns), not attributed
- beside 2.1: session 72025ed4 $0.01 (11 turns), not attributed
- beside 2.1: session f7f32620 $0.06 (54 turns), not attributed
- beside 2.1: session 975b27f0 $0.02 (22 turns), not attributed
- beside 2.1: session 7a9bda8c $0.05 (53 turns), not attributed
- beside 2.1: session 21130663 $0.02 (31 turns), not attributed
- beside 2.1: session 2ad21c5e $0.02 (35 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 87.8k | 27 |
| aiostreams.rs | 45.4k | 10 |
| ui.rs | 31.7k | 6 |
| PHASE_PLAN.md | 21.4k | 3 |
| mock_server.rs | 19.7k | 5 |
| core_jellyfin_dto.ts | 10.0k | 2 |
| cache.rs | 9.7k | 2 |
| updater.rs | 9.6k | 2 |
| build.yml | 7.9k | 1 |
| core_jellyfin_library.ts | 6.2k | 2 |
| file (write) | chars | n |
|---|---|---|
| PRE_PA3_STATE.md | 296 | 1 |
| mock_server.rs | 45 | 1 |
| result kind | chars | n |
|---|---|---|
| bash other | 994.0k | 76 |
| Read | 276.5k | 78 |
| Grep | 184.2k | 50 |
| tools/pa_ext.py | 148.8k | 26 |
| tools/plan_edit.py | 101.9k | 9 |
| run.sh | 82.4k | 26 |
| tools/cookbook_add.sh | 11.5k | 4 |
| tools/task_log.py | 9.7k | 1 |
| tools/run_cleanup.py | 7.9k | 2 |
| tools/commit_task.sh | 2.5k | 5 |
- spilled: 7 results, 233.0k chars on disk, 0 read whole
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,119 (n 6, prev —) · retriever-web 4,515 (n 3, prev —)
- outline credit: 3 outlines · 1 followed by a ranged read · 30.0k chars credited
- warm pings: 0 pings over 0 runs, 0 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0000 + relay $0.0000 + re-arm $0.0000 = $0.0000 vs rewrites replaced $0.0000, cheaper than one rewrite: n/a, undelivered 0
- toasts by cause (waiting): question 0, review 0, replan 0, permission 0, input 2, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 4, relay 0, re-arm 0, other 80, relay cost $0.0000
- retriever re-asks: 0 of 0 retriever briefs repeat a lookup of the same run
- noise: 23 lines 1.4k chars — usage: : 17 lines/1.1k, No such file or directory: 6 lines/351
- price: read $0.18/Mtok · 1h write $7.38/Mtok · output $18.45/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 14584 chars, 125 requests

## Agent runs
- T9 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 114k | $0.815 | saved $3.14 | completed | parent ca9130d0
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 102k | $1.084 | saved - | completed | parent ca9130d0
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 100k | $1.140 | saved - | completed | parent ca9130d0
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 151k | $2.033 | saved - | completed | parent ca9130d0
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 175k | $2.300 | saved - | completed | parent ca9130d0
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 128k | $1.389 | saved - | completed | parent ca9130d0
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 106k | $1.201 | saved - | completed | parent ca9130d0
- T7 | pa-expert | expert | claude-opus-5-6 | low | ctx 88k | $0.891 | saved - | completed | parent ca9130d0
- T8 | pa-expert | expert | claude-opus-5-6 | low | ctx 67k | $0.644 | saved - | completed | parent ca9130d0
- T9 | pa-expert | expert | claude-opus-5-6 | low | ctx 51k | $0.385 | saved - | completed | parent ca9130d0
- T9 | auditor | other | claude-opus-5-6 | - | ctx - | - | saved - | running | parent ab91797f

## Discussions
- I3 | Richiesta dello sviluppatore 1 (da fare per prima): la Home mostra solo i primi 6 cataloghi (fino ad "Azione e Adrenalin | deferred:gen2
- I4 | Richiesta 2: i "titoli simili" nella scheda escono leggermente dal riquadro (docs/feedback-gen2/scheda-film.webp) -> Gen | deferred:gen2
- I5 | Richiesta 3: logo del titolo al posto del testo nella scheda, senza stretcharlo; metadati (loghi, copertine, poster) pre | deferred:gen2
- I6 | Richiesta 4: cliccando un titolo in "Continua a guardare" non deve apparire nemmeno per un attimo la pagina di ricerca d | deferred:gen2
- I7 | Richiesta 5: in "Continua a guardare" (landscape) gli episodi mostrano l'immagine dell'episodio, i film l'immagine lands | deferred:gen2
- I8 | Richiesta 6: pulsanti veri disegnati al posto di quelli con caratteri da tastiera (x, <, >), ovunque (docs/feedback-gen2 | deferred:gen2
- I9 | Richiesta 7: impostazioni che usano tutta la finestra, o una bella tendina; oggi l'elenco si taglia (docs/feedback-gen2/ | deferred:gen2
- I10 | Richiesta 8: logo del titolo anche nell'hero banner -> Gen 2 | deferred:gen2
- I11 | Richiesta 9: angoli di poster e hero banner un po' smussati, non troppo -> Gen 2 | deferred:gen2
- I12 | Richiesta 10: Home più bella, moderna, cozy, minimal, semplice e funzionale; la stessa grafica in tutte le sezioni, ness | deferred:gen2
- I13 | Richiesta 11: badge delle versioni come https://gist.github.com/marcopepsicola/18a6d717b348faebd9ffa0643e50d5ed (suoi, f | deferred:gen2
- I14 | Richiesta 12: app tradotta in più lingue, con scelta della lingua nelle impostazioni -> Gen 2 | deferred:gen2
- I15 | Richiesta 13: troppi badge su film e serie; una sezione nelle impostazioni per scegliere quali vedere (docs/feedback-gen | deferred:gen2
- I16 | Richiesta 14: centrare la scritta "Filtra versioni..." -> Gen 2 | deferred:gen2
- I17 | Rimasto da Gen 1: prova 7 (rete staccata: errori in rosso, avviso sui preferiti) mai fatta -> Gen 2 | deferred:gen2
- I18 | Rimasto da Gen 1: audio in ritardo al primo avvio di un episodio, causa non indagata; solo se lo sviluppatore lo rivede | deferred:gen3
- I19 | Rimasto da Gen 1: un crash o la chiusura forzata perdono ancora il punto di visione -> Gen 2 | deferred:gen2

## Deferred
- from T9: keep `target/trial/` until the developer has done T8's four checks (unconsumed)
- I3 (deferred:gen2): Richiesta dello sviluppatore 1 (da fare per prima): la Home mostra solo i primi 6 cataloghi (fino ad "Azione e Adrenalin
- I4 (deferred:gen2): Richiesta 2: i "titoli simili" nella scheda escono leggermente dal riquadro (docs/feedback-gen2/scheda-film.webp) -> Gen
- I5 (deferred:gen2): Richiesta 3: logo del titolo al posto del testo nella scheda, senza stretcharlo; metadati (loghi, copertine, poster) pre
- I6 (deferred:gen2): Richiesta 4: cliccando un titolo in "Continua a guardare" non deve apparire nemmeno per un attimo la pagina di ricerca d
- I7 (deferred:gen2): Richiesta 5: in "Continua a guardare" (landscape) gli episodi mostrano l'immagine dell'episodio, i film l'immagine lands
- I8 (deferred:gen2): Richiesta 6: pulsanti veri disegnati al posto di quelli con caratteri da tastiera (x, <, >), ovunque (docs/feedback-gen2
- I9 (deferred:gen2): Richiesta 7: impostazioni che usano tutta la finestra, o una bella tendina; oggi l'elenco si taglia (docs/feedback-gen2/
- I10 (deferred:gen2): Richiesta 8: logo del titolo anche nell'hero banner -> Gen 2
- I11 (deferred:gen2): Richiesta 9: angoli di poster e hero banner un po' smussati, non troppo -> Gen 2
- I12 (deferred:gen2): Richiesta 10: Home più bella, moderna, cozy, minimal, semplice e funzionale; la stessa grafica in tutte le sezioni, ness
- I13 (deferred:gen2): Richiesta 11: badge delle versioni come https://gist.github.com/marcopepsicola/18a6d717b348faebd9ffa0643e50d5ed (suoi, f
- I14 (deferred:gen2): Richiesta 12: app tradotta in più lingue, con scelta della lingua nelle impostazioni -> Gen 2
- I15 (deferred:gen2): Richiesta 13: troppi badge su film e serie; una sezione nelle impostazioni per scegliere quali vedere (docs/feedback-gen
- I16 (deferred:gen2): Richiesta 14: centrare la scritta "Filtra versioni..." -> Gen 2
- I17 (deferred:gen2): Rimasto da Gen 1: prova 7 (rete staccata: errori in rosso, avviso sui preferiti) mai fatta -> Gen 2
- I18 (deferred:gen3): Rimasto da Gen 1: audio in ritardo al primo avvio di un episodio, causa non indagata; solo se lo sviluppatore lo rivede
- I19 (deferred:gen2): Rimasto da Gen 1: un crash o la chiusura forzata perdono ancora il punto di visione -> Gen 2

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

## Plain-English Recap
Fase 2.1 (Cataloghi completi) chiusa su conferma dello sviluppatore. La Home mostra tutti i cataloghi tranne la Live TV e carica ogni riga quando sta per comparire, al massimo 4 richieste insieme; i poster si scaricano solo in vista (massimo 6 insieme, 400 in memoria); Film e Serie caricano i propri titoli scorrendo; la ricerca interroga tutti i cataloghi che la accettano; titoli simili dentro il riquadro e "Filtra versioni..." centrato. `cargo test`: 215 passati, smoke test superato. Exe di prova in target/trial/release (dice ancora 1.2.0), nessuna release in questa fase. Codice di opencode-go/deepseek.
Aperti: tutto provato solo con server finti; le quattro prove sull'istanza vera non sono state riferite (se compaiono "Film", "Serie TV" e "More Like This" non si sa). La ricerca mostra i risultati solo quando tutti i cataloghi hanno risposto; chiudendo l'app durante il caricamento i cataloghi appena arrivati non vengono salvati; le pagine Film e Serie copiano ancora l'intera lista dei titoli a ogni fotogramma.
