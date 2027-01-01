# PhaseEnd — Phase 2.7: Etichette sui poster: al massimo una scritta breve per poster, con regole scritte e una casella che le spegne (implements Gen 2.7)
Approved: 2026-12-31 | Closed: 2027-01-01 | Planner: claude-opus-5-6/high | Tasks: 11 done, 0 superseded

## Milestone
Milestone: i poster mostrano al massimo un'etichetta ("Nuova uscita", "Nuovi episodi", "Dal regista X", "Con X") e la casella "Etichette sui poster" nella sezione Badge delle impostazioni la spegne; lo sviluppatore lo controlla con l'exe di prova sulla propria istanza
Confirmed by the developer at the close.

## Tasks
- T1 — Regole delle etichette: scegliere al massimo una scritta per titolo, con funzione pura e test | Done: a pure function gives a title no label or one label by the plan's four rules, with tests on every limit; nothing calls it yet, the screen is unchanged. Summary: L'app ora sa decidere quale scritta mettere su un titolo: "Nuova uscita", "Nuovi episodi", "Dal regista X" o "Con X", in quest'ordine e mai più di una. Un dato mancante, sbagliato o futuro non dà mai una scritta. A schermo non si vede ancora nulla: mancano i dati e il disegno, che arrivano con i prossimi lavori. | commit: 8e7a8b8 | tasks/T1.md | logs/T1.md
- T2 — Dati dall'istanza: conservare data di uscita, registi e serie finita per ogni titolo | Done: every title from catalogs, instance search, resume list and disk copy keeps release date, directors and "series ended"; nothing shows them yet. Summary: L'app ora conserva tre dati che l'istanza mandava già e che prima buttava via: la data di uscita, i registi e se una serie è finita. Restano anche nella copia su disco, e i file salvati dalle versioni precedenti si leggono ancora. Un dato mancante o strano resta vuoto senza far sparire il titolo. A schermo non cambia nulla: servono alle etichette dei prossimi lavori. | commit: c43c499 | tasks/T2.md | logs/T2.md
- T3 — Etichetta sul poster: disegnarla in ogni pagina e rimettere la casella che la spegne | Done: "Nuova uscita" shows on the right posters of every page, and "Etichette sui poster" in the Badge section turns the labels off and on at once. Summary: Sui poster dei titoli usciti da poco ora si legge "Nuova uscita", in alto a sinistra: in Home, Film, Serie, catalogo, ricerca e titoli simili, mai su "Continua a guardare". La casella "Etichette sui poster" è in cima alla sezione Badge delle Impostazioni, accesa di partenza; chi l'aveva spenta la ritrova spenta. Un titolo senza etichetta si disegna come prima. Le altre tre scritte hanno già il loro aspetto, ma compaiono quando arrivano i dati dei prossimi lavori. | commit: 6d9d6c8 | tasks/T3.md | logs/T3.md
- T4 — Registi e attori già visti: leggere i film guardati del profilo e usarli nelle etichette | Done: "Dal regista X" and "Con X" show on posters from what the active profile watched, read once a day and kept on disk per profile. Summary: Sui poster ora compaiono "Dal regista X" e "Con X", scelti in base ai film che il profilo ha guardato, a "Continua a guardare" e alle serie iniziate. L'app chiede l'elenco all'istanza in sottofondo, una volta al giorno per profilo, e alla riapertura lo riprende dal disco. Un film finito adesso conta subito. I profili restano separati anche se si cambia mentre la risposta sta arrivando. | commit: 7e9bf62 | tasks/T4.md | logs/T4.md
- T5 — Dati da TMDB: chiedere episodi recenti, date e persone solo per i poster visibili, con memoria su disco | Done: "Nuovi episodi" shows on series, and a film's missing date or people come from TMDB, asked only for posters in view and kept on disk. Summary: Ora l'app chiede a TMDB l'ultimo episodio delle serie e, per i film, la data o le persone che l'istanza non dà. Lo fa solo per i poster visibili da mezzo secondo, al massimo due richieste insieme e sempre dopo le immagini. Le risposte restano su disco, un giorno per le serie e 30 per i film, così alla riapertura le etichette ci sono subito. Lo scorrimento della Home non è rallentato. | commit: 212fb22 | tasks/T5.md | logs/T5.md
- T6 — Prova completa ed exe di prova: guardare ogni pagina con le etichette e farla vedere allo sviluppatore | Done: 1198 tests pass, only the poster pages and the Badge section changed, and `C:\Users\97pap\Desktop\StreamFast\target\trial-2.7\release\streamfast.exe` passes `--smoke-test`; the developer's answer is missing. Summary: Ho confrontato tutte le schermate con quelle della 2.6 approvata: cambiano solo le pagine con i poster e la sezione Badge. Con la casella spenta i poster tornano identici a prima. Due test nuovi fallivano ogni tanto per colpa loro, non dell'app: sono corretti. L'exe di prova è pronto e quelli vecchi sono intatti. Tutto è provato con dati finti: sulla tua istanza e col TMDB vero non l'ha ancora provato nessuno. | commit: 9bfcc66 | tasks/T6.md | logs/T6.md
- T7 — Phase cleanup: move what the repo still needs out of .run/2.7/ | Done: the approved label rules head `src/poster_labels.rs`, C0060 says how to make the 2.7 pictures again and was tried, no screenshot is tracked, the trial folders are intact; 1217 tests pass. Summary: Le regole delle etichette approvate sono scritte in testa al file che le applica. Le immagini approvate non sono nel repo: la ricetta per rifarle è stata provata davvero e le ridà uguali, tranne le scene di caricamento e una della pagina Serie. Lì "Nuovi episodi" arriva mezzo secondo dopo e a volte la foto è scattata prima: è un limite delle foto di prova, non un difetto visto nell'app. Il codice dell'app non è cambiato. | commit: - | tasks/T7.md | logs/T7.md
- T8 — Scelta delle lingue nei badge | Done: in Impostazioni, Badge, audio and subtitle languages are chosen separately, saved, and the versions show and count only those; 1217 tests pass; trial exe in target/trial-2.7b/. Summary: The Badge section has two new lists, one for audio and one for subtitles, each with "Tutte" and "Nessuna". At the start all languages are shown, as before. Hidden languages leave the versions and the "+N" counter, but typing them in the versions filter still finds them. The example in the page follows the choice. | commit: a66549e | tasks/T8.md | logs/T8.md
- T9 — Scelta semplice di audio e sottotitoli nel player | Done: the player menus show one entry per language with its Italian name, the best track behind it, forced subtitles apart; 1238 tests pass; trial exe in target/trial-2.7c/. Summary: The Audio and Sub menus no longer show codecs or technical titles. Each language appears once and the app plays its best track: more channels first, then the better codec, never a commentary when there is another. Forced subtitles have their own entry, and the preferred language now picks the full subtitles instead of the first track in the file, which was often the forced one. | commit: e1c564e | tasks/T9.md | logs/T9.md
- T10 — Etichette Vincitore Oscar e Candidato Oscar sui poster | Done: posters show "Vincitore Oscar" or "Candidato Oscar", from the catalog's awards text or from a list built into the app; 1251 tests pass. Summary: Films that won or were nominated for an Oscar now carry a label. The app reads it from the catalog when the catalog says so, otherwise from a built-in list of 5243 films made from Wikidata, so there is no key and no request while it runs. The list was compared with the pages of all 98 ceremonies and corrected by hand where Wikidata was wrong or silent. | commit: 989df74 | tasks/T10.md | logs/T10.md
- T11 — Etichette Nuova stagione, Di tendenza, Miniserie e icone disegnate | Done: posters can say "Nuova stagione", "Di tendenza" and "Miniserie", and all nine labels have their own drawn coloured icon; 1277 tests pass; trial exe in target/trial-2.7d/. Summary: The three new labels come from TMDB and appear only when its data says so; without a TMDB key they are missing and nothing is asked. One label per poster, in the order of R158. The icons are shapes drawn by the app, 16 pixels wide, seen readable on the smallest poster (212 x 318) over light, dark, busy and missing pictures. | commit: f57b1c2 | tasks/T11.md | logs/T11.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0067 | Date limit tests that pass for the wrong reason: choose today, then break each rule | test,date,limits,mutation,brief | 2026-12-31 | 2.7/T1 | -
C0068 | A timing that never draws what it measures; a test of the app's start in a child process | test,timing,speed,environment,config,flaky | 2026-12-31 | 2.7/T3 | -
C0069 | One profile's private data once a day: late answers, deletions, no mixing | profiles,concurrency,cache,privacy,jellyfin,test | 2026-12-31 | 2.7/T4 | -
C0070 | Answers of a second source kept on disk: failed is not nothing, late writes, posters in view | tmdb,cache,concurrency,queue,profiles,egui,timing,test | 2026-12-31 | 2.7/T5 | -
C0071 | Tests that fail only in the full run: late manifest, count at a pause; album pictures with watched films and TMDB | test,flaky,concurrency,tmdb,screenshot,verify | 2026-12-31 | 2.7/T6 | -
C0072 | Player track menus: raw libmpv track-list data, pure entry rules, test MKV with forced and 5.1 tracks | player,libmpv,track-list,audio,subtitles,ffmpeg,test | 2027-01-01 | 2.7/T9 | -
C0073 | Film awards from Wikidata by IMDb id, and how to check the list against Wikipedia | wikidata,wikipedia,oscar,awards,labels,script,verify | 2027-01-01 | 2.7/T10 | -
C0074 | Small icons drawn with egui shapes, and new season, miniseries and weekly ranking from TMDB | egui,icons,ui,tmdb,labels,test,flaky | 2027-01-01 | 2.7/T11 | -

## Research
R2.7-001 | phase 2.7 plan: which label data the instance gives and what TMDB must add | Poster labels: what AIOStreams and TMDB really send (dates, people, played titles) | poster-labels, aiostreams, jellyfin, people, premiere-date, isplayed, tmdb, credits, last-episode, rate-limit, phase-2.7 | retriever-web (hand-back, 20-call limit) checked again on the source files and written down by pa-planner | 2026-12-31 | 31 lines
R2.7-002 | phase 2.7 plan, `## Interfaces` and task split: dates, people, watched titles, TMDB queue and caches | Poster labels: data the app holds per title, watched titles, TMDB layer (HEAD 92aabf9) | poster-labels, catalog-item, people, premiere-date, watched, tmdb, cache, mock, tests, phase-2.7 | retriever-code (hand-back, 20-call limit, no file written) completed and written down by pa-planner | 2026-12-31 | 30 lines
R2.7-003 | phase 2.7 plan, poster labels + "Etichette sui poster" checkbox. Interfaces and task split. | Poster labels (phase 2.7): code touched, signatures, call sites | posters, cards, settings, badges, config, screens, tests, phase-2.7 | retriever-code | 2026-12-31 | 192 lines
R2.7-004 | Digest for phase 2.7 plan: poster labels ("Nuova uscita", "Nuovi episodi", "Dal regista X", "Con X") with an on/off checkbox in Impostazioni. Read-only; named files only, no logs. | Poster labels and phase 2.7: what past documents bind or help | poster-labels, badges, tmdb, aiostreams, jellyfin, credits, release-dates, rate-limit, phase-2.6, phase-2.7, deferred | retriever-digest | 2026-12-31 | 69 lines
R2.7-005 | Where to get "Oscar winner / nominee" (and similar) data per movie or series by IMDb or TMDB id, for poster labels. No new user API key; free public GitHub release. | Award data sources for Oscar labels on posters (by IMDb/TMDB id) | awards, oscars, stremio, cinemeta, omdb, wikidata, tmdb, posters | retriever-web | 2027-01-01 | 44 lines

## Audit
- seed: median 30k, max 30k, n=11 (phase 2.7)
- previous phase 2.6: median 29k, growth 2.6%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 11022 bytes
- cookbook/INDEX.md: 11314 bytes
- rules/INDEX.md: 3253 bytes
### Carry audit — phase 2.7 (2026-12-31T17:31:35Z → open UTC, 2 sessions, 321 requests)
- beside 2.7: session 647edc2b $0.01 (11 turns), not attributed
- beside 2.7: session 071794bc $0.01 (20 turns), not attributed
- beside 2.7: session 5c427af9 $0.02 (31 turns), not attributed
- beside 2.7: session 051b5582 $0.01 (22 turns), not attributed
- beside 2.7: session e0ab5991 $0.05 (53 turns), not attributed
- beside 2.7: session da35931b $0.06 (71 turns), not attributed
- beside 2.7: session 9f699255 $0.04 (56 turns), not attributed
- beside 2.7: session 0f012402 $0.05 (65 turns), not attributed
- beside 2.7: session 65cd535f $0.09 (84 turns), not attributed
- beside 2.7: session 9453680b $0.04 (68 turns), not attributed
- beside 2.7: session 7e5ee1ac $0.04 (33 turns), not attributed
- beside 2.7: session 42db27f4 $0.13 (116 turns), not attributed
- beside 2.7: session afa68281 $0.11 (105 turns), not attributed
- beside 2.7: session 7810aece $0.01 (19 turns), not attributed
- beside 2.7: session 7a53d415 $0.00 (10 turns), not attributed
- beside 2.7: session 67b1535c $0.03 (42 turns), not attributed
- beside 2.7: session c65831af $0.05 (70 turns), not attributed
- beside 2.7: session 9c894b13 $0.06 (61 turns), not attributed
- beside 2.7: session bfc42a4b $0.03 (38 turns), not attributed
- beside 2.7: session 8776ab34 $0.03 (23 turns), not attributed
- beside 2.7: session 1d62595b $0.11 (85 turns), not attributed
- beside 2.7: session 8f955e86 $0.05 (53 turns), not attributed
- beside 2.7: session 26dd1f0d $0.04 (69 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 945.5k | 128 |
| ui.rs | 187.0k | 33 |
| aiostreams.rs | 107.2k | 29 |
| d.txt | 64.0k | 3 |
| c1.diff | 63.6k | 2 |
| versions_view.rs | 55.3k | 5 |
| settings_view.rs | 49.8k | 12 |
| series_open.rs | 48.2k | 2 |
| widgets.rs | 45.2k | 4 |
| updater.rs | 42.7k | 6 |
| file (write) | chars | n |
|---|---|---|
| T2.c2.md | 8.9k | 1 |
| retriever-web-award-data-sources.md | 4.6k | 1 |
| INBOX.md | 1.5k | 2 |
| label_icons.rs | 400 | 1 |
| HOW_WE_WORK.md | 242 | 3 |
| speed.rs | 58 | 1 |
| result kind | chars | n |
|---|---|---|
| bash other | 3.0M | 317 |
| Read | 2.6M | 811 |
| Grep | 795.6k | 262 |
| tools/pa_ext.py | 250.5k | 55 |
| tools/plan_edit.py | 190.0k | 18 |
| run.sh | 121.0k | 76 |
| tools/cookbook_add.sh | 90.7k | 23 |
| Glob | 71.1k | 29 |
| other | 44.4k | 167 |
| tools/run_cleanup.py | 29.4k | 5 |
| MCP blocks (the) | 950 | 1 |
- spilled: 5 results, 166.6k chars on disk, 0 read whole
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,155 (n 28, prev 6,155) · retriever-digest 6,140 (n 3, prev 6,140) · retriever-web 4,560 (n 22, prev 4,570)
- outline credit: 27 outlines · 3 followed by a ranged read · 125.7k chars credited
- warm pings: 2 pings over 2 runs, 1 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0363 + relay $0.0000 + re-arm $0.0000 = $0.0363 vs rewrites replaced $0.5160, cheaper than one rewrite: yes, undelivered 0
- toasts by cause (waiting): question 0, review 1, replan 0, permission 0, input 9, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 123, relay 0, re-arm 8, other 757, relay cost $0.0000
- retriever re-asks: 0 of 1 retriever briefs repeat a lookup of the same run
- noise: 49 lines 2.9k chars — usage: : 37 lines/2.1k, No such file or directory: 12 lines/813
- price: read $0.18/Mtok · 1h write $7.07/Mtok · output $17.69/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 22580 chars, 321 requests (prev 509908 chars, 158 requests, growth -95.6%)
- flag: C:\Users\97pap\Desktop\StreamFast\src\ui.rs read 128× / 945526 chars > audit.file_chars_flag
- flag: 2 tool-source reads by retriever-code, retriever-digest
  C:/Users/97pap/.claude/projects/C--Users-97pap-Desktop-StreamFast/ca9130d0-8600-46cb-9c2d-cbbacffb4818/tool-results/toolu_01Betmy1B93q8fnvCLkJ8mc7.txt  133 chars  retriever-digest
  C:/Users/97pap/.claude/projects/C--Users-97pap-Desktop-StreamFast/ca9130d0-8600-46cb-9c2d-cbbacffb4818/tool-results/toolu_01WhZr6fgUPbpCm7VaghpAXz.txt  133 chars  retriever-code

## Agent runs
- T6 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 136k | $1.264 | saved $1.58 | completed | parent ca9130d0
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 83k | $0.910 | saved - | completed | parent ca9130d0
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 126k | $1.405 | saved - | completed | parent ca9130d0
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 229k | $3.142 | saved $0.47 | completed | parent ca9130d0
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 182k | $2.385 | saved - | completed | parent ca9130d0
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 261k | $4.124 | saved $0.11 | completed | parent ca9130d0
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 172k | $2.343 | saved - | completed | parent ca9130d0
- T11 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 159k | $1.462 | saved - | completed | parent f16948f8
- T8 | pa-expert | expert | claude-opus-5-6 | low | ctx 133k | $1.708 | saved $0.19 | completed | parent f16948f8
- T7 | pa-expert | expert | claude-opus-5-6 | low | ctx 101k | $1.155 | saved - | completed | parent f16948f8
- T7 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 26k | $0.010 | saved - | completed | parent a8cb27ed
- T9 | pa-expert | expert | claude-opus-5-6 | low | ctx 144k | $1.748 | saved - | completed | parent f16948f8
- T10 | pa-expert | expert | claude-opus-5-6 | low | ctx 163k | $2.513 | saved - | completed | parent f16948f8
- T11 | pa-expert | expert | claude-opus-5-6 | low | ctx 189k | $2.936 | saved - | completed | parent f16948f8
- T11 | pa-claude | partner | - | - | ctx - | - | saved - | running | parent f16948f8
- T11 | auditor | other | claude-opus-5-6 | - | ctx - | - | saved - | running | parent f16948f8

## Discussions
- I38 | 2027-01-01 (sviluppatore, per dopo): riproduzione automatica intelligente. Invece di far partire la prima versione, misu | deferred:gen3

## Deferred
- from T11: trial exe target/trial-2.7d/release/streamfast.exe, sha256 892e9806f1ae; the five short checks for the developer are in the report of T11. (unconsumed)
- I38 (deferred:gen3): 2027-01-01 (sviluppatore, per dopo): riproduzione automatica intelligente. Invece di far partire la prima versione, misu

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

## Plain-English Recap
Fase 2.7 (etichette sui poster) chiusa su conferma dello sviluppatore. Sui poster c'è al massimo un'etichetta con icona disegnata, in quest'ordine: Nuova uscita, Nuova stagione, Nuovi episodi, Vincitore Oscar, Candidato Oscar, Di tendenza, Dal regista, Con, Miniserie; si spengono da Impostazioni, Badge. In Badge si scelgono le lingue audio e dei sottotitoli mostrate sulle versioni. Nel player c'è una voce per lingua con la traccia migliore, e i forzati a parte. 1277 test verdi; exe di prova in target/trial-2.7d/. La fase non pubblica nulla. Non provati sulla sua istanza: etichette nuove e player; le etichette nuove nemmeno con il TMDB vero. Aperti: Nuova stagione, Di tendenza e Miniserie richiedono la chiave TMDB; l'elenco Oscar incluso può mancare di qualche titolo; commento audio e secondo sottotitolo della stessa lingua non più selezionabili; correzione Linux e macOS da fare prima della prossima release; riproduzione automatica adatta alla connessione per dopo.
