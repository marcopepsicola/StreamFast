# PhaseEnd — Phase 2.2: Ripresa affidabile: far partire subito il video, salvare il punto e verificare gli aggiornamenti (implements Gen 2.2)
Approved: 2026-12-29 | Closed: 2026-12-30 | Planner: claude-sonnet-5-6/medium | Tasks: 7 done, 0 superseded

## Milestone
Milestone: un clic in Continua a guardare porta dritto al video senza mostrare l'elenco delle versioni; se chiudo l'app a forza, alla riapertura il titolo riparte al massimo pochi secondi prima; lo sviluppatore lo controlla sulla propria istanza con i punti del Context
Confirmed by the developer at the close.

## Tasks
- T1 — Schermata di avvio: passare dal clic in Continua a guardare al video senza mostrare l'elenco | Done: a click in "Continua a guardare" shows a start screen from the click frame to the first video frame; the versions window opens only when nothing can start. Summary: Cliccando un titolo in "Continua a guardare" compare subito una schermata con immagine, nome, indicatore e "Annulla", che resta fino al primo fotogramma del video. "Annulla" ed Esc riportano alla Home, e un elenco che arriva dopo non fa partire nulla. L'elenco delle versioni si apre solo se la versione ricordata non c'è più, se è vuoto o se la ricerca fallisce, con il messaggio d'errore. Vista nella finestra vera con un film di prova, non con il server reale. | commit: 42aeb3d | tasks/T1.md | logs/T1.md
- T2 — Punto sul disco: salvare la posizione ogni 5 secondi durante la visione, separata per profilo | Done: during playback the watch position goes to `watch_positions.json`, per profile, every 5 s at most and at once on pause. It is not read back at start yet. Summary: Mentre guardi un video, l'app salva sul PC il punto raggiunto, al massimo ogni 5 secondi e subito quando metti in pausa. Se l'app si chiude di colpo, il punto resta scritto; per ora però la riapertura usa ancora solo quello del server. La voce sparisce quando il server conferma la chiusura, a fine video, con "rimuovi" e "già visto"; "Disconnetti" cancella il file. Provato con un server finto, e con la libmpv vera solo per lo spostamento iniziale; non sull'istanza reale né nella finestra vera. | commit: b88ff3d | tasks/T2.md | logs/T2.md
- T3 — Punto sul server: inviare la posizione ogni 10 secondi mentre il video va | Done: during playback the server gets `/Sessions/Playing`, then `/Sessions/Playing/Progress` every 10 s at most and at each pause and resume; every confirmation updates `server_secs` on disk. Summary: Mentre guardi un video, l'app comunica al server il punto raggiunto ogni 10 secondi e subito quando metti in pausa o riprendi. Se l'app si chiude di colpo, anche il server ha un punto recente, non solo il PC. Un server lento o spento non disturba il video: gli invii vanno uno alla volta e quelli saltati non si accumulano. Provato con un server finto, non sull'istanza reale né nella finestra vera. | commit: d487907 | tasks/T3.md | logs/T3.md
- T4 — Recupero alla riapertura: ripartire dal punto salvato dopo un crash o una chiusura forzata | Done: each load of Continua a guardare compares the points left on disk with the server's, sends the good ones and removes them only once confirmed. Summary: Se StreamFast si chiude di colpo, alla riapertura il titolo torna in "Continua a guardare" e il video riparte dal punto salvato sul PC, che viene anche inviato al server. Se l'invio non riesce, l'app parte comunque da quel punto e riprova al caricamento successivo. Se nel frattempo hai continuato su un altro dispositivo, vale il punto del server. Ogni profilo recupera solo i suoi punti. Provato con un server finto, non sull'istanza reale né nella finestra vera. | commit: 5a02e22 | tasks/T4.md | logs/T4.md
- T5 — Aggiornamento verificato: installare il file scaricato solo se coincide con l'impronta di GitHub | Done: an update is installed only when the SHA-256 of the downloaded bytes equals the digest GitHub publishes for that file. Summary: Prima di installare un aggiornamento, StreamFast controlla che il file scaricato sia identico a quello pubblicato su GitHub. Se è diverso, o se il controllo non si può fare, non installa nulla e dice di riprovare o di scaricarlo dalla pagina delle release. Protegge da file rovinati o alterati durante lo scaricamento, non da chi riuscisse a modificare la release stessa. Provato con un server locale, senza un aggiornamento vero. | commit: ffd0995 | tasks/T5.md | logs/T5.md
- T6 — Prova completa: verificare avvio, recupero e aggiornamento e costruire l'app da provare | Done: `cargo test` green (312); `C:\Users\97pap\Desktop\StreamFast\target\trial\release\streamfast.exe`, libmpv embedded, passes `--smoke-test` and stays open in `--mock-demo`. Summary: L'app con le novità di questa fase è pronta da provare. Si avvia da sola in una cartella vuota, fa partire un video di prova e la versione dimostrativa resta aperta senza errori. Avvio diretto, recupero dopo una chiusura forzata e controllo degli aggiornamenti sono provati con server finti: sull'istanza vera può confermare i primi due solo lo sviluppatore, con i sette punti qui sotto. | commit: - | tasks/T6.md | logs/T6.md
- T7 — Pulizia della fase: spostare ciò che serve ancora fuori da .run/2.2/ | Done: nothing the project needs is left only in `.run/2.2/`; `assets/libmpv-2.dll` is absent; the trial exe is intact. Summary: Ho controllato la cartella temporanea della fase e non c'era nulla da spostare: contiene solo le istruzioni date ai coder e i log di build e test. Le tecniche imparate erano già nel progetto. La copia di libmpv usata per costruire l'app era già stata tolta nel task precedente, e l'app da provare è ancora al suo posto. | commit: - | tasks/T7.md | logs/T7.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0017 | Test a screen that covers the window from the click to the first video frame | test,ui,egui,libmpv,opengl | 2026-12-29 | 2.2/T1 | -
C0018 | Know when a libmpv seek has really arrived before trusting the position | libmpv,seek,resume,test | 2026-12-30 | 2.2/T2 | -
C0019 | Send background reports one at a time and in order, and prove it | test,http,threads,jellyfin,playback | 2026-12-30 | 2.2/T3 | -
C0020 | Recover a watch point after a crash when the server's list lags behind | test,resume,crash,jellyfin,profiles | 2026-12-30 | 2.2/T4 | -
C0021 | Test the updater without replacing the running exe | test,updater,sha256,http | 2026-12-30 | 2.2/T5 | -
C0022 | Check whether update() runs while the window is minimized | test,eframe,minimized,window,playback | 2026-12-30 | 2.2/T6 | -

## Research
R2.2-001 | phase 2.2 plan, `## Interfaces`: replace versions window with player start screen | Resume card click -> player path (src/ui.rs at HEAD) | ui, resume, versions-modal, playback, phase-2.2 | retriever-code | 2026-12-29 | 158 lines
R2.2-002 | phase 2.2 `## Interfaces`, update check against GitHub's published SHA-256 | Updater map for SHA-256 verification (HEAD, read-only) | updater, sha256, release-assets, libmpv, phase-2.2 | retriever-code | 2026-12-29 | 68 lines
R2.2-003 | phase 2.2 plan, `## Interfaces`: crash-safe watch position (map only, read-only) | Watch position map at HEAD (phase 2.2 crash-safe watch position) | watch-position, resume, mpv, imf-media-engine, jellyfin, cache, ui, tests | retriever-code | 2026-12-29 | 126 lines
R2.2-004 | phase 2.2 plan, generic Rust desktop client (verify downloads; save watch position during playback) | GitHub release asset digest, sha2 0.11, AIOStreams Jellyfin watch-state | github-releases, sha256, rust, sha2, jellyfin, aiostreams, watch-state | retriever-web | 2026-12-29 | 69 lines

## Audit
- seed: median 26k, max 27k, n=7 (phase 2.2)
- previous phase 2.1: median 26k, growth 1.2%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 8340 bytes
- cookbook/INDEX.md: 3041 bytes
- rules/INDEX.md: 3253 bytes
### Carry audit — phase 2.2 (2026-12-29T20:35:41Z → open UTC, 1 sessions, 199 requests)
- beside 2.2: session 42254fd0 $0.08 (84 turns), not attributed
- beside 2.2: session 0dfadd44 $0.01 (15 turns), not attributed
- beside 2.2: session f1abe66a $0.04 (37 turns), not attributed
- beside 2.2: session 0a115029 $0.02 (30 turns), not attributed
- beside 2.2: session 82f9d068 $0.04 (33 turns), not attributed
- beside 2.2: session 0afca554 $0.03 (33 turns), not attributed
- beside 2.2: session 2113a491 $0.08 (52 turns), not attributed
- beside 2.2: session f5fc94a5 $0.01 (15 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 427.0k | 91 |
| ui.rs | 214.6k | 36 |
| d.txt | 128.0k | 6 |
| c1.diff | 127.3k | 4 |
| updater.rs | 59.6k | 7 |
| aiostreams.rs | 56.1k | 15 |
| mpv.rs | 51.6k | 10 |
| R2.2-004.md | 19.6k | 2 |
| mock_server.rs | 19.0k | 4 |
| R2.2-002.md | 17.9k | 2 |
| file (write) | chars | n |
|---|---|---|
| INBOX.md | 1.9k | 6 |
| result kind | chars | n |
|---|---|---|
| Read | 1.3M | 248 |
| bash other | 681.5k | 100 |
| Grep | 225.7k | 68 |
| tools/pa_ext.py | 128.1k | 29 |
| tools/plan_edit.py | 85.6k | 7 |
| run.sh | 38.8k | 24 |
| tools/cookbook_add.sh | 19.2k | 4 |
| other | 10.1k | 93 |
| tools/run_cleanup.py | 5.6k | 2 |
| tools/outline.py | 5.0k | 3 |
- spilled: 4 results, 133.9k chars on disk, 0 read whole
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,139 (n 9, prev 6,139) · retriever-web 4,616 (n 4, prev 4,616)
- outline credit: 12 outlines · 3 followed by a ranged read · 212.8k chars credited
- warm pings: 0 pings over 0 runs, 0 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0000 + relay $0.0000 + re-arm $0.0000 = $0.0000 vs rewrites replaced $0.0000, cheaper than one rewrite: n/a, undelivered 0
- toasts by cause (waiting): question 0, review 0, replan 0, permission 0, input 18, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 16, relay 0, re-arm 0, other 136, relay cost $0.0000
- retriever re-asks: 0 of 0 retriever briefs repeat a lookup of the same run
- noise: 22 lines 1.5k chars — usage: : 16 lines/1.0k, No such file or directory: 6 lines/514
- price: read $0.14/Mtok · 1h write $5.71/Mtok · output $14.29/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 12364 chars, 199 requests (prev 40843 chars, 126 requests, growth -69.7%)

## Agent runs
- T7 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 209k | $3.205 | saved $6.61 | completed | parent ca9130d0
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 208k | $3.136 | saved $0.32 | completed | parent ca9130d0
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 165k | $2.309 | saved - | completed | parent ca9130d0
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 144k | $1.726 | saved - | completed | parent ca9130d0
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 181k | $2.363 | saved - | completed | parent ca9130d0
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 89k | $0.934 | saved - | completed | parent ca9130d0
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 75k | $0.767 | saved - | completed | parent ca9130d0
- T7 | pa-expert | expert | claude-opus-5-6 | low | ctx 53k | $0.400 | saved - | completed | parent ca9130d0
- T7 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 72k | $0.336 | saved - | running | parent ca9130d0

## Discussions
- I20 | Badge fatti da Antigravity (lo sviluppatore: "ora vanno bene"): src/badges.rs, BADGE_NOTE.md e una riga in src/lib.rs, c | deferred:2.6
- I21 | Bozze Home di Antigravity in StreamFast-antigravity\design: non entusiasmano lo sviluppatore, la migliore era variant-1; | deferred:2.4
- I22 | SCELTA dello sviluppatore per la Home (2026-12-30, sostituisce le note precedenti sulle bozze): design\variant-1-refined | deferred:2.4
- I23 | Disegno della Home: se lo sviluppatore manda schermate di app o siti che gli piacciono, usarle come riferimento (chieder | deferred:2.4

## Deferred
- from T7: keep `target/trial/` until the developer has done T6's seven checks (unconsumed)
- I20 (deferred:2.6): Badge fatti da Antigravity (lo sviluppatore: "ora vanno bene"): src/badges.rs, BADGE_NOTE.md e una riga in src/lib.rs, c
- I21 (deferred:2.4): Bozze Home di Antigravity in StreamFast-antigravity\design: non entusiasmano lo sviluppatore, la migliore era variant-1;
- I22 (deferred:2.4): SCELTA dello sviluppatore per la Home (2026-12-30, sostituisce le note precedenti sulle bozze): design\variant-1-refined
- I23 (deferred:2.4): Disegno della Home: se lo sviluppatore manda schermate di app o siti che gli piacciono, usarle come riferimento (chieder

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-30 router: T2 next -> done
- 2026-12-30 router: T3 next -> done
- 2026-12-30 router: T4 next -> done
- 2026-12-30 router: T5 next -> done
- 2026-12-30 router: T6 next -> done
- 2026-12-30 router: T7 next -> done

## Plain-English Recap
Fase 2.2 (Ripresa affidabile) chiusa su richiesta dello sviluppatore prima della sua prova: "chiudi la 2.2 e inizia a fare altro, ti dico dopo io". "Continua a guardare" parte direttamente, con schermata di avvio al posto dell'elenco delle versioni; il punto si salva sul PC ogni 5 secondi e sul server ogni 10, e si recupera dopo un crash; un aggiornamento si installa solo se il file coincide con quello pubblicato. cargo test: 312 passati, smoke test superato, solo con server finti. Exe di prova: target/trial/release/streamfast.exe (dice ancora 1.2.0). APERTO: i sette punti di prova in tasks/T6.md (3 della 2.2, 4 rimasti dalla 2.1) non sono ancora stati provati; lo sviluppatore riferirà dopo. L'aggiornamento vero si verifica con la prossima release.
