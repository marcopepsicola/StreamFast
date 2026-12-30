# PhaseEnd — Phase 2.3: Loghi e immagini: mostrare il logo del titolo e le immagini orizzontali giuste, presto (implements Gen 2.3)
Approved: 2026-12-30 | Closed: 2026-12-30 | Planner: claude-sonnet-5-6/medium | Tasks: 10 done, 0 superseded

## Milestone
Milestone: banner e scheda mostrano il logo del titolo non deformato, Continua a guardare mostra l'immagine dell'episodio o quella orizzontale del film, e se manca la chiave TMDB l'app lo dice; lo sviluppatore lo controlla sulla propria istanza con i punti del Context
Confirmed by the developer at the close.

## Tasks
- T1 — Server finto e misura: provare loghi ed episodi senza istanza e misurare i tempi di oggi | Done: `--mock-demo-jellyfin` opens the app on a local fake Jellyfin server with delayed images; an ignored test measures when the Home pictures arrive. `cargo test`: 323 passed, 1 ignored. Summary: L'app si può provare con un server Jellyfin finto, senza rete, con titoli che coprono i casi dei loghi e delle immagini mancanti. Una misura a parte dice quando le immagini della Home compaiono davvero. Oggi, con 150 ms di ritardo per passaggio, lo sfondo del banner e le immagini in vista arrivano dopo circa 0,35 secondi e il logo non viene mai chiesto. | commit: 550e9bb | tasks/T1.md | logs/T1.md
- T2 — Immagini senza token: non mandarlo ad altri siti né scriverlo su disco, cache valida tra sessioni | Done: the session token reaches only the instance and is in no image address or saved catalog; the image cache works across sessions, with a 300 MB limit and a 150-day age limit. `cargo test`: 359 passed, 1 ignored. Summary: Il token della sessione ora arriva solo alla tua istanza: quando un'immagine sta su un altro sito, l'app la chiede senza credenziali. I file salvati non lo contengono più, e quelli vecchi si ripuliscono al primo avvio. Le immagini già viste si ritrovano su disco anche dopo un nuovo accesso. La cache non supera 300 MB e la svuotano sia "Svuota cache" sia Disconnetti. È provato con server finti, non sull'istanza vera. | commit: f0a7493 | tasks/T2.md | logs/T2.md
- T3 — Dati delle immagini: leggere logo, immagine orizzontale e immagini della serie dagli elenchi | Done: every title carries its logo address, an ordered list of landscape pictures and its IMDb/TMDB ids, with the same number of requests. `cargo test`: 379 passed, 1 ignored. Summary: L'app ora sa, per ogni film, serie ed episodio, dove trovare il logo e le immagini orizzontali, con l'ordine in cui provarle. Per un episodio viene prima la sua immagine, poi quelle della serie, mai il poster. Sono dati che il server mandava già, quindi non c'è nessuna richiesta in più. Un dato strano in un titolo non fa più sparire tutta la riga. Loghi e immagini nuove si vedranno con i task successivi. È provato con server finti, non sull'istanza vera. | commit: 07cddf2 | tasks/T3.md | logs/T3.md
- T4 — Coda unica: scaricare prima le immagini in vista, con un solo tetto per tutte | Done: posters, backdrops and episode pictures go through one queue, at most 6 downloads together and about 200 MB in memory; it also handles logos and landscape pictures, which no screen asks for yet. `cargo test`: 403 passed, 1 ignored. Summary: Tutte le immagini dei titoli passano ora da una sola coda. Arrivano prima quelle del banner e della scheda aperta, poi quelle che si vedono, poi quelle vicine; ciò che si supera scorrendo prima che parta non viene scaricato. La memoria ha un limite e un'immagine a schermo non viene mai buttata. Loghi e immagini orizzontali sono pronti nella coda ma non ancora mostrati: tocca ai task successivi. È provato con server finti; nessuno ha ancora guardato lo scorrimento né provato l'istanza vera. | commit: 8ad4fe2 | tasks/T4.md | logs/T4.md
- T5 — Logo del titolo: mostrarlo in proporzione nel banner e nella scheda, altrimenti il nome scritto | Done: the Home banner and the detail sheet show the title's logo whole and in proportion, or the written name when there is no usable logo. `cargo test`: 419 passed, 1 ignored. Summary: Nel banner e nella scheda c'è ora il logo del titolo, intero e mai stirato; se manca, non si scarica o è quasi nero resta il nome scritto. Il logo poggia dove poggiava il nome e cresce verso l'alto, quindi testi e "Riproduci" non si spostano mai. L'ho guardato nella demo con loghi finti, in finestra normale e piccola; i loghi veri li vedrà per primo lo sviluppatore. | commit: 1a7ecea | tasks/T5.md | logs/T5.md
- T6 — Continua a guardare: mostrare l'immagine dell'episodio o quella orizzontale del film, mai il poster ritagliato | Done: "Continua a guardare" shows only landscape pictures or the name; start screen and sheet header use backdrop, then landscape, then poster last. `cargo test`: 428 passed, 1 ignored. Summary: In "Continua a guardare" un episodio mostra la propria immagine o, se manca, quella della serie; un film mostra quella orizzontale. Se non c'è nessuna immagine adatta resta il nome su fondo scuro, mai il poster tagliato. Anche la schermata di avvio e l'intestazione della scheda usano il poster solo quando non c'è altro. È provato con server finti; nessuno ha ancora guardato la finestra vera né provato l'istanza vera. | commit: b733098 | tasks/T6.md | logs/T6.md
- T7 — Chiave TMDB: leggerla dall'istanza, dire se manca e citare TMDB nelle Informazioni | Done: the TMDB key is read from `data.userData` once per connection, kept in memory only and forgotten at Disconnetti; Informazioni shows its state, logo and notice. `cargo test`: 452 passed, 1 ignored. Summary: StreamFast legge dalla tua istanza la chiave TMDB a ogni collegamento, senza rallentare la finestra e senza mai salvarla sul computer. In Impostazioni, Informazioni, dice se la chiave c'è, manca o non si è potuta leggere, a che cosa serve e dove si mette, con il logo e la citazione di TMDB. Se manca e un'immagine in vista ne aveva bisogno, un avviso grigio lo dice una sola volta per avvio. È provato con server finti: nessuno ha ancora guardato la finestra vera né provato l'istanza vera. La chiave per ora si legge soltanto: a usarla per le immagini pensa il prossimo task. | commit: 89dfbbe | tasks/T7.md | logs/T7.md
- T8 — Ripiego TMDB: cercare lì solo loghi e immagini che l'istanza non manda | Done: with the key, a logo or wide picture the instance cannot give comes from TMDB in banner, open sheet (episode stills too) and "Continua a guardare". `cargo test`: 480 passed, 1 ignored. Summary: Quando la tua istanza non manda il logo o l'immagine orizzontale di un titolo, StreamFast li cerca su TMDB con la tua chiave, solo per quello che stai guardando e una volta sola per sessione. Il logo è in italiano, altrimenti in inglese, altrimenti senza lingua. Se TMDB chiede di rallentare, le ricerche si fermano per un po' senza messaggi; se rifiuta la chiave, lo dicono le Informazioni. È provato con server finti: nessuno ha ancora provato il vero TMDB né guardato la finestra vera. | commit: 3e12f07 | tasks/T8.md | logs/T8.md
- T9 — Prova completa e versione 1.3.0: rimisurare i tempi e preparare novità ed exe di prova | Done: version 1.3.0 with its notes; `C:\Users\97pap\Desktop\StreamFast\target\trial-2.3\release\streamfast.exe` passes `--smoke-test` in empty folders; `cargo test` green (480); secrets check clean. Summary: La versione 1.3.0 è pronta da provare, con il testo delle novità già scritto. Le immagini della Home arrivano nello stesso tempo di prima, circa 0,35 secondi con il ritardo finto, ma ora ci sono anche il logo e le immagini orizzontali. Alla riapertura, con le immagini già salvate, bastano circa 0,05 secondi. Nei commit non pubblicati non ci sono indirizzo, uuid o password della tua istanza. Tutto è provato con server finti: l'istanza vera e il vero TMDB li prova per primo lo sviluppatore. | commit: a99c29f | tasks/T9.md | logs/T9.md
- T10 — Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.3/ | Done: nothing still needed lives only in the phase's scratch; `assets/libmpv-2.dll` is absent; both trial builds are intact. Summary: Ho controllato la cartella di lavoro della fase: contiene solo registri dei comandi e istruzioni già usate dai coder. Script, test, tecniche e misure erano già al loro posto nel progetto, quindi non c'era nulla da spostare. I due programmi di prova sono identici a quelli registrati e restano dove sono. | commit: - | tasks/T10.md | logs/T10.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0023 | Measure when pictures reach the screen, with a fake Jellyfin server | test,images,timing,jellyfin,egui | 2026-12-30 | 2.3/T1 | -
C0024 | See what the app really draws when screen captures are white | ui,screenshot,egui,windows,verify | 2026-12-30 | 2.3/T1 | -
C0025 | Follow redirects by hand so a secret header stays on our server | http,redirect,ureq,token,privacy,images | 2026-12-30 | 2.3/T2 | -
C0026 | Read server lists so an odd field never loses the list | serde,json,jellyfin,stremio,errors | 2026-12-30 | 2.3/T3 | -
C0027 | Test the image queue: cap, order, abandoned downloads and memory | test,images,queue,concurrency,memory,scroll,jellyfin | 2026-12-30 | 2.3/T4 | -
C0028 | Look at every logo case of the banner and the sheet, and test that nothing moves | test,ui,logo,screenshot,layout,jellyfin,egui | 2026-12-30 | 2.3/T5 | -
C0029 | Tell which source a painted picture came from, and prove the poster is never drawn | test,ui,images,landscape,poster,jellyfin | 2026-12-30 | 2.3/T6 | -
C0030 | Keep a secret read from the server in memory only, and prove it does not leak | test,secrets,privacy,tmdb,jellyfin,logo | 2026-12-30 | 2.3/T7 | -
C0031 | Search a second source only for pictures the server cannot give, once per session | images,tmdb,queue,http,secrets,test | 2026-12-30 | 2.3/T8 | -
C0032 | Build a trial exe with libmpv inside and check commits for secrets before a release | release,build,libmpv,secrets,smoke-test,timing | 2026-12-30 | 2.3/T9 | -

## Research
R2.3-001 | map the client layer phase 2.3 (title logos, landscape, episode images) changes. Read-only. | Client image layer map at HEAD c004b4a (for phase 2.3 Interfaces) | phase-2.3, images, types, aiostreams, cache, mock, tmdb, interfaces | retriever-code | 2026-12-30 | 126 lines
R2.3-002 | map how the UI loads and draws images and titles, as input to the phase 2.3 `## Interfaces` section. Read-only. | Image loading and drawing map at HEAD c004b4a (for phase 2.3 Interfaces) | phase-2.3, images, posters, load-queue, hero, detail-sheet, continue-watching, start-screen, interfaces | retriever-code | 2026-12-30 | 148 lines
R2.3-003 | digest for drafting phase 2.3 (Loghi e immagini) and its release task | Digest: images (2.1-2.2 research), release 1.2.0 prep, image-related task notes, for phase 2.3 | digest, images, logos, tmdb, aiostreams, jellyfin, release, phase-1.4, phase-2.1, phase-2.2, phase-2.3 | retriever-digest | 2026-12-30 | 182 lines
R2.3-004 | generic question on the public open-source project github.com/Viren070/AIOStreams (main). No project or user data sent. | AIOStreams Jellyfin image tags, item ids, image route and /api/user (source reading) | aiostreams, jellyfin, images, item-ids, api-user, source-reading | retriever-web | 2026-12-30 | 53 lines
R2.3-005 | Verify current TMDB API v3 image endpoints, IMAGE sizes, auth, rate limit, terms; AIOStreams Jellyfin image/tag behaviour from source. Fetched 2026-12-30 (today). | TMDB v3 image/ID facts and AIOStreams Jellyfin image behaviour (for generic desktop client phase plan) | tmdb, images, logos, backdrops, stills, aiostreams, jellyfin, research | retriever-web | 2026-12-30 | 76 lines
R2.3-006 | TMDB About-page attribution wording, approved logo files, prominence rules, API key URL | TMDB attribution sentence, logo files, and API key page | tmdb, attribution, logo, legal, about-page | retriever-web | 2026-12-30 | 38 lines

## Audit
- seed: median 27k, max 27k, n=10 (phase 2.3)
- previous phase 2.2: median 26k, growth 1.7%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 8817 bytes
- cookbook/INDEX.md: 4526 bytes
- rules/INDEX.md: 3253 bytes
### Carry audit — phase 2.3 (2026-12-30T08:20:11Z → open UTC, 1 sessions, 282 requests)
- beside 2.3: session d7e1daa8 $0.06 (23 turns), not attributed
- beside 2.3: session 274a8728 $0.06 (68 turns), not attributed
- beside 2.3: session 6b69ad05 $0.06 (50 turns), not attributed
- beside 2.3: session e603c226 $0.05 (58 turns), not attributed
- beside 2.3: session ed4f5a82 $0.04 (44 turns), not attributed
- beside 2.3: session 93a786b4 $0.05 (53 turns), not attributed
- beside 2.3: session 0aa46ee1 $0.09 (79 turns), not attributed
- beside 2.3: session 8ac2ca23 $0.08 (79 turns), not attributed
- beside 2.3: session afe4ad19 $0.08 (77 turns), not attributed
- beside 2.3: session dd184ca6 $0.04 (45 turns), not attributed
- beside 2.3: session 558eaa32 $0.08 (78 turns), not attributed
- beside 2.3: session c641e050 $0.06 (41 turns), not attributed
- beside 2.3: session 9760402e $0.13 (86 turns), not attributed
- beside 2.3: session 752a3d4f $0.02 (32 turns), not attributed
- beside 2.3: session 7c856668 $0.00 (11 turns), not attributed
- beside 2.3: session d1296d61 $0.02 (17 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 428.4k | 90 |
| ui.rs | 123.2k | 21 |
| aiostreams.rs | 73.5k | 24 |
| d.txt | 64.0k | 3 |
| c1.diff | 63.6k | 2 |
| title_logo.rs | 63.5k | 4 |
| layout.rs | 47.3k | 23 |
| updater.rs | 42.7k | 6 |
| ui.rs | 36.9k | 28 |
| tmdb.rs | 33.3k | 2 |
| file (write) | chars | n |
|---|---|---|
| T2.c2.md | 17.9k | 2 |
| T3.c1.md | 9.3k | 1 |
| T6.c1.md | 7.4k | 1 |
| T2.c1.md | 7.1k | 1 |
| retriever-web-tmdb-attribution-logo.md | 3.8k | 1 |
| RELEASE_NOTES.md | 2.1k | 2 |
| INBOX.md | 350 | 1 |
| result kind | chars | n |
|---|---|---|
| bash other | 1.7M | 199 |
| Read | 1.3M | 335 |
| Grep | 413.6k | 126 |
| tools/pa_ext.py | 258.5k | 47 |
| tools/plan_edit.py | 161.1k | 10 |
| tools/cookbook_add.sh | 58.7k | 14 |
| run.sh | 54.0k | 29 |
| other | 37.2k | 91 |
| tools/run_cleanup.py | 4.6k | 2 |
| tools/research_add.py | 3.9k | 2 |
- spilled: 6 results, 210.0k chars on disk, 0 read whole
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,119 (n 14, prev 6,119) · retriever-digest 6,140 (n 1, prev 6,140) · retriever-web 4,542 (n 8, prev 4,542)
- outline credit: 15 outlines · 6 followed by a ranged read · 273.5k chars credited
- warm pings: 0 pings over 0 runs, 0 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0000 + relay $0.0000 + re-arm $0.0000 = $0.0000 vs rewrites replaced $0.0000, cheaper than one rewrite: n/a, undelivered 0
- toasts by cause (waiting): question 0, review 0, replan 0, permission 0, input 3, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 83, relay 0, re-arm 8, other 539, relay cost $0.0000
- retriever re-asks: 0 of 5 retriever briefs repeat a lookup of the same run
- noise: 35 lines 2.2k chars — usage: : 23 lines/1.4k, No such file or directory: 12 lines/833
- price: read $0.17/Mtok · 1h write $6.84/Mtok · output $17.11/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 14192 chars, 282 requests (prev 44020 chars, 200 requests, growth -67.8%)
- flag: 1 tool-source reads by retriever-digest
  C:/Users/97pap/.claude/projects/C--Users-97pap-Desktop-StreamFast/ca9130d0-8600-46cb-9c2d-cbbacffb4818/tool-results/toolu_01Betmy1B93q8fnvCLkJ8mc7.txt  133 chars  retriever-digest

## Agent runs
- T10 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 164k | $1.705 | saved $1.87 | running | parent ca9130d0
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 196k | $3.374 | saved - | completed | parent ca9130d0
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 160k | $2.024 | saved - | completed | parent ca9130d0
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 130k | $1.452 | saved - | completed | parent ca9130d0
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 189k | $2.383 | saved $0.04 | completed | parent ca9130d0
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 160k | $1.949 | saved - | completed | parent ca9130d0
- T5 | retriever-code | retriever | claude-haiku-5-5 | medium | ctx 24k | $0.006 | saved - | completed | parent ca9130d0
- T5 | retriever-code | retriever | claude-haiku-5-5 | medium | ctx 39k | $0.010 | saved - | completed | parent ca9130d0
- T5 | retriever-code | retriever | claude-haiku-5-5 | medium | ctx 27k | $0.010 | saved - | completed | parent ca9130d0
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 143k | $1.594 | saved $0.26 | completed | parent ca9130d0
- T7 | pa-expert | expert | claude-opus-5-6 | low | ctx 147k | $1.889 | saved - | completed | parent ca9130d0
- T7 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 12k | $0.004 | saved - | completed | parent aa9a06ed
- T7 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 18k | $0.006 | saved - | completed | parent aa9a06ed
- T8 | pa-expert | expert | claude-opus-5-6 | low | ctx 210k | $2.604 | saved - | completed | parent ca9130d0
- T9 | pa-expert | expert | claude-opus-5-6 | low | ctx 138k | $2.020 | saved - | completed | parent ca9130d0
- T10 | pa-expert | expert | claude-opus-5-6 | low | ctx 53k | $0.405 | saved - | completed | parent ca9130d0
- T10 | auditor | other | claude-opus-5-6 | - | ctx - | - | saved - | running | parent ca9130d0

## Discussions
- I24 | Antigravity ha portato lo stile in egui (copia StreamFast-antigravity, commit 9b939fa..3d04a9f: src/theme.rs, src/widget | deferred:2.4
- I25 | Antigravity (copia StreamFast-antigravity): src/badge_prefs.rs (commit fb4b4ac, ce7d75f), da rivedere e collegare -> 2.6 | deferred:2.6
- I26 | Antigravity: src/labels.rs e LABELS_NOTE.md (commit a71014f), da rivedere; la regola "Dal regista/Con" così metterebbe u | deferred:2.7
- I27 | Antigravity: src/i18n.rs, solo il meccanismo (commit 70e594a), da rivedere -> 2.8 | deferred:2.8

## Deferred
- from T10: the phase close must keep `target/trial/` and `target/trial-2.3/` until the developer reports on the checks. (unconsumed)
- I24 (deferred:2.4): Antigravity ha portato lo stile in egui (copia StreamFast-antigravity, commit 9b939fa..3d04a9f: src/theme.rs, src/widget
- I25 (deferred:2.6): Antigravity (copia StreamFast-antigravity): src/badge_prefs.rs (commit fb4b4ac, ce7d75f), da rivedere e collegare -> 2.6
- I26 (deferred:2.7): Antigravity: src/labels.rs e LABELS_NOTE.md (commit a71014f), da rivedere; la regola "Dal regista/Con" così metterebbe u
- I27 (deferred:2.8): Antigravity: src/i18n.rs, solo il meccanismo (commit 70e594a), da rivedere -> 2.8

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

## Plain-English Recap
Fase 2.3 (Loghi e immagini) chiusa su conferma dello sviluppatore. Banner e scheda mostrano il logo del titolo intero e in proporzione, altrimenti il nome; "Continua a guardare" mostra l'immagine dell'episodio o quella orizzontale del film, mai il poster; ciò che l'istanza non manda arriva da TMDB con la chiave di chi la usa, letta a ogni connessione e tenuta solo in memoria; le Informazioni dicono se la chiave c'è e citano TMDB; una sola coda per le immagini (massimo 6 insieme, cache 300 MB); il token non va più ad altri siti né su disco. Versione 1.3.0 preparata (exe in target/trial-2.3/), non etichettata né pubblicata. cargo test: 480 passati, 1 ignorato, solo con server finti. APERTO: lo sviluppatore non ha riferito l'esito dei singoli punti di T9, né dei sette rimasti da 2.1 e 2.2; prima del tag v1.3.0 servono quell'esito e un nuovo controllo dei segreti; dopo la pubblicazione verificare che GitHub riporti il digest dei file.
