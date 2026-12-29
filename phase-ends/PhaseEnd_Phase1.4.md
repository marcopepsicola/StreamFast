# PhaseEnd — Phase 1.4: Prova reale: verificare l'app sull'istanza vera e preparare la versione 1.2.0 (implements Gen 1.4)
Approved: 2026-12-29 | Closed: 2026-12-29 | Planner: claude-opus-5-6/high | Tasks: 6 done, 0 superseded

## Milestone
Milestone: lo sviluppatore ha completato la lista di sette prove sulla propria istanza (accesso, profilo, catalogo, riproduzione, ripresa dell'ultima versione, un errore di rete) e la versione 1.2.0 è pronta: resta solo la riga `! git push origin main v1.2.0`, che lancia lui
Confirmed by the developer at the close.

## Tasks
- T1 — Versione 1.2.0: aggiornare il numero nei quattro punti e scrivere le note di rilascio | Done: the four version points say 1.2.0, the release step publishes `RELEASE_NOTES.md` as its text, `cargo test` green, 117 passed. Summary: L'app ora si presenta come versione 1.2.0 su tutti i sistemi. È pronto anche il testo delle novità, nove righe in italiano semplice, che comparirà da solo nella pagina della release: finora quella pagina era vuota. La pubblicazione vera si vedrà solo quando partirà il tag. | commit: 6d2c0de | tasks/T1.md | logs/T1.md
- T2 — Prova sull'istanza vera: costruire l'app definitiva e farla provare allo sviluppatore | Done: `target/release/streamfast.exe` 1.2.0 with embedded libmpv passes `--smoke-test` on its own; tests green without ffmpeg. The seven checks are not done yet. Summary: L'app 1.2.0 è pronta da provare: contiene già il motore video e funziona anche in una cartella vuota. I test sono verdi anche nelle condizioni della compilazione automatica su Windows. Mancano solo le sette prove sull'istanza vera, che può fare solo lo sviluppatore. | commit: - | tasks/T2.md | logs/T2.md
- T3 — Release pronta: creare il tag v1.2.0 e preparare la riga di push | Done: il tag annotato locale `v1.2.0` esiste sul commit 8282198, con `cargo test` verde (126) e nessun dato privato nei commit da pubblicare. Summary: La versione 1.2.0 è pronta da pubblicare. Le note ora dicono anche che film ed episodi riprendono da dove erano rimasti. Il codice con il tag è lo stesso della build provata sull'istanza vera. Manca solo il push, che fa lo sviluppatore. | commit: 8282198 | tasks/T3.md | logs/T3.md
- T4 — Pulizia della fase: spostare ciò che serve ancora fuori da .run/1.4/ | Done: `.run/1.4/` holds nothing the project still needs; `assets/libmpv-2.dll` removed; tag `v1.2.0` still on T3's commit 8282198; `cargo test` green without the DLL, 126 passed. Summary: Nella cartella temporanea della fase c'erano solo log e istruzioni già eseguite, quindi non c'era nulla da spostare. Ho tolto la copia di libmpv usata per la build di prova: era fuori da git e la CI scarica la sua. I test sono ancora tutti verdi e l'app che hai provato è rimasta al suo posto. | commit: - | tasks/T4.md | logs/T4.md
- T5 — Difetti della prova: il progresso non si salva (film ed episodio ripartono da capo) e l'app ha richiesto di nuovo l'accesso | Done: film ed episodio ripartono dal punto salvato, dopo la chiusura del video o dell'intera app. Provato con server finto e libmpv vera, non ancora sull'istanza vera. Summary: L'app mandava al server il punto raggiunto ma non lo rileggeva mai, quindi ogni video partiva da zero; succedeva già nella 1.1.7. Chiudendo l'intera app durante un video, il punto non veniva nemmeno inviato. Ora l'app lo invia in entrambi i casi e riparte da lì, anche cambiando versione. L'accesso è servito perché i dati salvati non c'erano più: l'effetto è quello del pulsante "Disconnetti", non di un difetto trovato nell'app. | commit: d058bf8 | tasks/T5.md | logs/T5.md
- T6 — Riprova sull'istanza vera: ricostruire l'exe 1.2.0 e far ripetere allo sviluppatore le prove fallite (accesso e progresso) | Done: `target/trial/release/streamfast.exe` 1.2.0, built with the T5 fix and embedded libmpv, passes `--smoke-test`. The developer's three checks are not done yet. Summary: L'app corretta è pronta da provare, in una cartella nuova perché quella vecchia era ancora aperta e bloccava il suo file. Si avvia e fa partire un video di prova con il motore video incluso. Accesso e ripresa sull'istanza vera può confermarli solo lo sviluppatore. | commit: - | tasks/T6.md | logs/T6.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0009 | Test that the watch position survives closing the video or the app | test,ui,resume,seek,libmpv | 2026-12-29 | 1.4/T5 | -

## Research
R1.4-001 | phase 1.4 plan (manual test on real instance, then release) | Version bump 1.1.7 to new: libmpv lookup, updater, release workflow | version, libmpv, updater, release, build.yml, cleanup, cargo | retriever-code | 2026-12-29 | 76 lines
R1.4-002 | list of user-visible changes since v1.1.7, and the manual checks on a real AIOStreams server and window, for the phase 1.4 plan | Manual checks owed by phases 1.1-1.3, and release-note lines since v1.1.7 | manual-test, aiostreams, versions, continua-a-guardare, errors, catalogs, release-notes, phase-1.4 | retriever-digest | 2026-12-29 | 80 lines
R1.4-003 | AIOStreams /jellyfin watch progress (Stopped/Playing/Progress, Resume, UserData) | AIOStreams Jellyfin API: watch progress storage and return | aiostreams, jellyfin, playstate, watch-progress, source-review | retriever-web | 2026-12-29 | 51 lines

## Audit
- seed: median 26k, max 26k, n=6 (phase 1.4)
- previous phase 1.3: median 26k, growth 0.0%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 8343 bytes
- cookbook/INDEX.md: 1337 bytes
- rules/INDEX.md: 2963 bytes
### Carry audit — phase 1.4 (2026-12-29T14:43:39Z → open UTC, 1 sessions, 98 requests)
- beside 1.4: session 325ea159 $0.00 (13 turns), not attributed
- beside 1.4: session 20df8f7d $0.07 (70 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 310.5k | 77 |
| aiostreams.rs | 73.3k | 20 |
| updater.rs | 25.2k | 4 |
| mpv.rs | 22.8k | 12 |
| mock_server.rs | 21.4k | 5 |
| PRE_PA3_STATE.md | 15.9k | 3 |
| mpv_live_stress_test.rs | 15.5k | 10 |
| PhaseEnd_Phase1.3.md | 13.2k | 1 |
| PhaseEnd_Phase1.2.md | 11.5k | 1 |
| PhaseEnd_Phase1.1.md | 9.8k | 1 |
| file (write) | chars | n |
|---|---|---|
| retriever-web-aiostreams-jellyfin-watch-progress.md | 4.6k | 1 |
| build_progress.py | 898 | 1 |
| HOW_WE_WORK.md | 310 | 2 |
| result kind | chars | n |
|---|---|---|
| Read | 604.7k | 171 |
| bash other | 473.0k | 64 |
| Grep | 303.3k | 79 |
| tools/pa_ext.py | 89.9k | 16 |
| tools/plan_edit.py | 47.9k | 8 |
| other | 33.7k | 58 |
| run.sh | 29.2k | 11 |
| tools/run_cleanup.py | 16.3k | 5 |
| Glob | 12.6k | 6 |
| tools/card.py | 10.0k | 1 |
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,390 (n 10, prev 6,390) · retriever-digest 5,990 (n 2, prev 5,990) · retriever-web 4,445 (n 4, prev 4,445)
- outline credit: 3 outlines · 0 followed by a ranged read · 0 chars credited
- warm pings: 0 pings over 0 runs, 0 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0000 + relay $0.0000 + re-arm $0.0000 = $0.0000 vs rewrites replaced $0.0000, cheaper than one rewrite: n/a, undelivered 0
- toasts by cause (waiting): question 0, review 0, replan 0, permission 0, input 4, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 8, relay 0, re-arm 0, other 107, relay cost $0.0000
- retriever re-asks: 0 of 1 retriever briefs repeat a lookup of the same run
- noise: 22 lines 1.5k chars — usage: : 16 lines/1.1k, No such file or directory: 5 lines/400, warning: in the working copy of: 1 lines/43
- price: read $0.16/Mtok · 1h write $6.23/Mtok · output $15.57/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 16708 chars, 98 requests (prev 23289 chars, 105 requests, growth -28.3%)
- flag: 1 tool-source reads by pa-claude
  C:/Users/97pap/Desktop/StreamFast/.claude/agents/pa-expert.md  2.0k chars  pa-claude

## Agent runs
- T6 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 197k | $3.235 | saved $11.06 | completed | parent 8b2d207e
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 70k | $0.676 | saved - | completed | parent 8b2d207e
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 59k | $0.571 | saved - | completed | parent 8b2d207e
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 162k | $2.107 | saved - | completed | parent 8b2d207e
- T5 | retriever-web | retriever | claude-haiku-5-5 | medium | ctx 29k | $0.011 | saved - | completed | parent afe060c3
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 51k | $0.489 | saved - | completed | parent 8b2d207e
- T4 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 79k | $0.413 | saved - | completed | parent 8b2d207e
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 57k | $0.691 | saved - | completed | parent 8b2d207e
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 63k | $0.544 | saved - | completed | parent 8b2d207e
- T4 | auditor | other | claude-opus-5-6 | - | ctx - | - | saved - | running | parent a9c34e65

## Discussions
- (none)

## Deferred
- from T5: T6 must check on the real server that the id in Items/Resume matches the one sent, movie and episode; ask the developer not to press Disconnetti before the reopening check, and whether they pressed it before the first trial (unconsumed)

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-29 router: T2 next -> done
- 2026-12-29 planner: added T5 — Difetti della prova: il progresso non si salva (film ed episodio ripartono da capo) e l'app ha richiesto di nuovo l'accesso
- 2026-12-29 planner: added T6 — Riprova sull'istanza vera: ricostruire l'exe 1.2.0 e far ripetere allo sviluppatore le prove fallite (accesso e progresso)
- 2026-12-29 router: T5 next -> done
- 2026-12-29 router: T6 next -> done
- 2026-12-29 router: T3 next -> done
- 2026-12-29 router: T4 next -> done

## Plain-English Recap
Fase 1.4 (Prova reale), ultima della generazione 1, chiusa su conferma dello sviluppatore. App alla 1.2.0; tag annotato `v1.2.0` solo in locale su 8282198, push a carico dello sviluppatore (`! git push origin main v1.2.0`). Corretto il progresso perso, presente già dalla 1.1.7: il punto veniva inviato ma mai riletto, e non inviato chiudendo tutta l'app. Sull'istanza vera lo sviluppatore ha confermato accesso, film ed episodio. `cargo test`: 126 passati. Dati privati dell'istanza assenti nei commit da pubblicare. Codice di opencode-go/deepseek.
Restano aperti: la prova 7 (rete staccata) non fatta, coperta solo da errori finti; audio in ritardo al primo avvio di un episodio, causa non indagata; la CI non ha mai eseguito questi commit (se fallisce: 1.2.1, senza spostare un tag pubblicato); un crash o la chiusura forzata perdono ancora il punto.
Generazione 1: un solo comando prova tutta l'app (1.1); ultima versione ricordata per titolo (1.2); pezzi scollegati tolti o collegati ed errori mostrati (1.3); prova reale e 1.2.0 (1.4). Rimandate alla prossima generazione: etichette sui poster da TMDB, verifica del file scaricato dall'aggiornamento.
