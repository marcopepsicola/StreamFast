# PhaseEnd — Phase 1.3: Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti (implements Gen 1.3)
Approved: 2026-12-29 | Closed: 2026-12-29 | Planner: claude-sonnet-5-6/medium | Tasks: 8 done, 0 superseded

## Milestone
Milestone: ogni opzione nelle Impostazioni ha un effetto visibile e, se il server non risponde, cataloghi, stagioni, episodi e versioni mostrano un messaggio in italiano invece di una lista vuota. Si prova con l'app vera: `& "$HOME\.cargo\bin\cargo.exe" run`, poi si spegne il Wi-Fi e si aprono un film e una serie mai aperti prima
Confirmed by the developer at the close.

## Tasks
- T1 — Impostazioni oneste: nascondere le etichette, applicare il volume salvato, correggere versione e avvisi | Done: "Etichette sui poster" is no longer drawn, the app starts at the saved volume, the Jellyfin header carries the Cargo.toml version, `cargo check` has no warnings. Summary: La casella "Etichette sui poster", che non faceva nulla, non compare più; il valore salvato resta nel file. L'app ora parte con il volume scelto nelle impostazioni invece che sempre a 100. Al server arriva la versione vera dell'app e la compilazione non dà più avvisi. Controllando le altre opzioni è emerso un difetto: dieci lingue preferite spesso non vengono riconosciute. | commit: 22d0ae4 | tasks/T1.md | logs/T1.md
- T2 — Elenco versioni: salvare la posizione sull'episodio giusto e far scaricare davvero "Aggiorna" | Done: after closing and reopening an episode's list, picking another version keeps the episode id in `active_playback_item_id`; "Aggiorna" sends a new request for that episode. Both tested; full `cargo test` green. Summary: Se durante un episodio si riapre l'elenco e si sceglie un'altra versione, la posizione viene ora salvata sull'episodio e non più sulla serie. "Aggiorna" chiede davvero le versioni al server, per il titolo mostrato nella finestra. L'elenco resta aperto e non parte nessun video, anche con l'avvio automatico acceso. | commit: a805d7d | tasks/T2.md | logs/T2.md
- T3 — Testo degli errori: messaggi del server in italiano, senza indirizzi né password | Done: every error `AioStreamsClient` returns for server calls is a fixed Italian sentence with no url, uuid, password or server text. Full `cargo test` green, 89 passed. Summary: Quando il server è spento, dà errore, rifiuta l'accesso o risponde in modo illeggibile, il client produce ora una frase chiara in italiano per ciascun caso. I testi tecnici non vengono più copiati, quindi indirizzo, uuid e password non possono comparire. Le frasi si vedranno in tutte le schermate con i prossimi task. | commit: 99f69ce | tasks/T3.md | logs/T3.md
- T4 — Scheda e versioni: mostrare l'errore quando stagioni, episodi o versioni non arrivano | Done: a failed load of seasons, episodes or versions shows its reason in red where "Nessun ..." was shown. Full `cargo test` green, 97 passed. Summary: Se il server non risponde, la scheda di una serie e l'elenco delle versioni dicono ora che cosa non si è caricato e perché. Quando invece il server risponde che non c'è nulla, resta il testo "Nessun ..." di prima. Riprovando, il messaggio sparisce. | commit: e0b5ef1 | tasks/T4.md | logs/T4.md
- T5 — Cataloghi: dire quali non si sono caricati, anche per Continua a guardare | Done: Home, Film and Serie name each catalog that failed and why; Home does it for Continua a guardare too. Full `cargo test` green, 106 passed. Summary: Se un catalogo non si carica, nella Home al suo posto si legge il suo nome e il motivo, e gli altri restano visibili. Se falliscono tutti per lo stesso motivo, il messaggio è uno solo. Film e Serie mostrano l'errore invece di "Nessun ... disponibile". Anche un errore di Continua a guardare si vede nella Home, e le schede già presenti restano. | commit: 4ad3cbd | tasks/T5.md | logs/T5.md
- T6 — Azioni sui titoli: avvisare quando preferito, visto, voto o rimozione falliscono | Done: a failed favorite, played, rating or removal shows an Italian notice for 6 seconds; a refused removal brings the card back in place. Full `cargo test` green, 116 passed. Summary: Se il server rifiuta un preferito, un "visto", un voto o una rimozione da Continua a guardare, in basso compare un avviso con il titolo e il motivo, sopra ogni finestra, e dopo 6 secondi sparisce da solo. La scheda da rimuovere sparisce subito; se il server rifiuta, torna al suo posto con la barra di avanzamento. Se tutto va bene non compare nulla. | commit: 6b5352b | tasks/T6.md | logs/T6.md
- T7 — Pulizia della fase: spostare ciò che serve ancora fuori da .run/1.3/ | Done: the one thing in `.run/1.3/` still needed and saved nowhere else, a warning repeated in the coder briefs, is now a standing coder note; final `cargo test` green, 116 passed. Summary: Nella cartella temporanea della fase c'erano solo le istruzioni date ai coder e i log delle prove. Da salvare c'era una sola avvertenza: i test non devono mai toccare la configurazione vera dell'app, che contiene la password. Ora arriva da sola a ogni coder esterno. L'ultima esecuzione completa dei test è verde. | commit: - | tasks/T7.md | logs/T7.md
- T8 — Lingue preferite: riconoscere le tracce con codice a tre lettere | Done: the preferred audio and subtitle language now matches tracks tagged with three-letter codes for the ten languages that were missing; `cargo test` green, 117 passed. Summary: Chi sceglieva svedese, danese, finlandese, norvegese, greco, ebraico, ucraino, ceco, rumeno o ungherese non otteneva nulla: l'opzione usa un codice a due lettere, le tracce ne portano uno a tre, e l'app non sapeva che indicano la stessa lingua. Ora li riconosce, comprese le varianti dello standard e i nomi in inglese e italiano, sia per l'audio sia per i sottotitoli. La prova è un test su etichette costruite come quelle del player, non un film vero in quelle lingue. | commit: 79f6393 | tasks/T8.md | logs/T8.md

## Decisions that still bind
-

## Rules proposed
- (none)

## Cookbook entries added
C0004 | Test which address a UI action asks the server | test,ui,streams,http | 2026-12-29 | 1.3/T2 | -
C0005 | Test that client errors leak no address, uuid or password | test,http,errors,privacy | 2026-12-29 | 1.3/T3 | -
C0006 | Test the series sheet, its errors and retries without network | test,ui,series,errors | 2026-12-29 | 1.3/T4 | -
C0007 | Test the browse page, its catalogs and loading errors | test,ui,catalogs,errors | 2026-12-29 | 1.3/T5 | -
C0008 | Test a title action, its refusal and the notice over every window | test,ui,actions,errors,egui | 2026-12-29 | 1.3/T6 | -

## Research
R1.3-001 | phase 1.3 plan (remove dead options, show hidden errors, two bug fixes); read-only, src/ and tests/ | Phase 1.3 code facts: settings, config, playback ids, Aggiorna, test support | settings, config, serde, playback, active_playback_item_id, aggiorna, streams_cache, mock_server, egui-tests, warnings | retriever-code | 2026-12-29 | 93 lines
R1.3-002 | map user-visible gaps when server fails, for phase 1.3 (Italian error messages instead of empty lists) | UI server-failure gaps (src/ui.rs, src/aiostreams.rs) | research, src, ui, aiostreams, error-handling, phase-1.3 | retriever-code | 2026-12-29 | 93 lines

## Audit
- seed: median 26k, max 26k, n=8 (phase 1.3)
- previous phase 1.2: median 25k, growth 0.1%
- CLAUDE.md: 1212 bytes (unchanged)
- .claude/skills/pa-external-agents/SKILL.md: 11415 bytes (unchanged)
- .claude/skills/pa-planning/SKILL.md: 10128 bytes (unchanged)
- .claude/skills/project-architect/SKILL.md: 10442 bytes (unchanged)
- .claude-state/memory/MEMORY.md: 161 bytes (unchanged)
- HOW_WE_WORK.md: 8189 bytes
- cookbook/INDEX.md: 1207 bytes
- rules/INDEX.md: 2963 bytes
### Carry audit — phase 1.3 (2026-12-29T13:45:21Z → open UTC, 1 sessions, 103 requests)
- beside 1.3: session 7a1c5d03 $0.00 (13 turns), not attributed
- beside 1.3: session bfca71f6 $0.01 (26 turns), not attributed
- beside 1.3: session 74705840 $0.02 (27 turns), not attributed
- beside 1.3: session e2862000 $0.02 (39 turns), not attributed
- beside 1.3: session 713c8072 $0.02 (31 turns), not attributed
- beside 1.3: session 77b0b1e5 $0.04 (44 turns), not attributed
- beside 1.3: session 4c39eff8 $0.00 (9 turns), not attributed

| file (read) | chars | n |
|---|---|---|
| ui.rs | 420.0k | 92 |
| aiostreams.rs | 120.5k | 30 |
| mock_server.rs | 21.4k | 5 |
| mpv.rs | 17.3k | 10 |
| PRE_PA3_STATE.md | 15.9k | 3 |
| mpv_live_stress_test.rs | 15.0k | 9 |
| cache.rs | 9.0k | 6 |
| updater.rs | 8.8k | 2 |
| config.rs | 7.4k | 2 |
| types.rs | 4.6k | 4 |
| file (write) | chars | n |
|---|---|---|
| T8.c1.md | 4.1k | 1 |
| build_progress.py | 898 | 1 |
| result kind | chars | n |
|---|---|---|
| Read | 652.9k | 169 |
| bash other | 519.5k | 61 |
| Grep | 277.8k | 69 |
| tools/pa_ext.py | 198.4k | 28 |
| tools/plan_edit.py | 90.1k | 10 |
| run.sh | 73.8k | 21 |
| tools/cookbook_add.sh | 13.8k | 3 |
| tools/outline.py | 13.5k | 2 |
| tools/card.py | 10.0k | 1 |
| tools/task_log.py | 9.0k | 2 |
- spilled: 2 results, 65.6k chars on disk, 0 read whole
- whole reads over 20.0k: 0
- seed floor: retriever-code 6,478 (n 9, prev 6,478) · retriever-digest 5,768 (n 1, prev 5,768) · retriever-web 4,424 (n 3, prev 4,424)
- outline credit: 5 outlines · 4 followed by a ranged read · 275.4k chars credited
- warm pings: 0 pings over 0 runs, 0 warmed waits over the TTL, rewrites across warmed waits 0, waits past the cap 0, cost: pings $0.0000 + relay $0.0000 + re-arm $0.0000 = $0.0000 vs rewrites replaced $0.0000, cheaper than one rewrite: n/a, undelivered 0
- toasts by cause (waiting): question 0, review 0, replan 0, permission 0, input 4, crash 0, idle 0, stop 0, subagent-stop 0, model 0, other 0
- router turns by cause: loop 96, relay 0, re-arm 0, other 128, relay cost $0.0000
- retriever re-asks: 0 of 0 retriever briefs repeat a lookup of the same run
- noise: 25 lines 1.5k chars — usage: : 21 lines/1.2k, No such file or directory: 4 lines/214
- price: read $0.17/Mtok · 1h write $6.67/Mtok · output $16.68/Mtok (phase model mix)
- median requests after a read: 0
- carry/request: 18182 chars, 103 requests (prev 28466 chars, 73 requests, growth -36.1%)
- flag: 1 tool-source reads by pa-claude
  C:/Users/97pap/Desktop/StreamFast/.claude/agents/pa-expert.md  2.0k chars  pa-claude

## Agent runs
- T8 | pa-claude | partner | claude-sonnet-5-6 | medium | ctx 177k | $2.605 | saved $8.32 | completed | parent 8b2d207e
- T1 | pa-expert | expert | claude-opus-5-6 | low | ctx 86k | $0.919 | saved - | completed | parent 8b2d207e
- T2 | pa-expert | expert | claude-opus-5-6 | low | ctx 90k | $0.976 | saved - | completed | parent 8b2d207e
- T3 | pa-expert | expert | claude-opus-5-6 | low | ctx 104k | $1.130 | saved $0.23 | completed | parent 8b2d207e
- T4 | pa-expert | expert | claude-opus-5-6 | low | ctx 109k | $1.177 | saved - | completed | parent 8b2d207e
- T5 | pa-expert | expert | claude-opus-5-6 | low | ctx 104k | $1.137 | saved - | completed | parent 8b2d207e
- T6 | pa-expert | expert | claude-opus-5-6 | low | ctx 117k | $1.378 | saved - | completed | parent 8b2d207e
- T7 | pa-expert | expert | claude-opus-5-6 | low | ctx 60k | $0.530 | saved - | completed | parent 8b2d207e
- T8 | pa-expert | expert | claude-opus-5-6 | low | ctx 67k | $0.672 | saved - | completed | parent 8b2d207e
- T8 | auditor | other | claude-opus-5-6 | - | ctx - | - | saved - | running | parent 8b2d207e

## Discussions
- (none)

## Deferred
- from T8: nothing (unconsumed)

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

## Plain-English Recap
Fase 1.3 (Pezzi scollegati) chiusa su conferma dello sviluppatore. Casella "Etichette sui poster" nascosta (codice TMDB e config restano); volume salvato applicato; errori del server in frasi italiane fisse senza indirizzi né password, mostrati in cataloghi, Continua a guardare, scheda, versioni e azioni sui titoli; posizione salvata sull'episodio giusto; "Aggiorna" scarica davvero; dieci lingue preferite riconosciute. `cargo test`: 117 passati, nessun avviso. Codice di opencode-go/deepseek. Non provato su server vero né guardato in finestra. Fuori ambito, da valutare: su indirizzi non /jellyfin preferito/visto/voto/rimozione riportano successo senza chiamare il server; righe catalogo identificate dal solo id; lingue indicate solo nel titolo non elencate.
