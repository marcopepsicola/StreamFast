# Phase 1.1 — Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso        (implements GENERATION_PLAN.md phase 1.1)
Milestone: su questo PC `cargo test` esegue tutti i test, compresi gli 8 del player con libmpv e ffmpeg veri, e se manca uno dei due fallisce dicendo quale e come rimediare, invece di risultare verde
Approved: 2026-12-29   Planner: claude-opus-5-6/high   Plan-hash: 79d28c338e40568987da717216af4efc194ca34f59e369b089eb541a4369cf28

## Context

Situazione controllata il 2026-12-29 (R1.1-005, R1.1-006, R0-002):

- Su questo PC non manca nulla da installare. ffmpeg 9.1 (full build) è nel PATH; libmpv è in `%LOCALAPPDATA%\StreamFast\` (`libmpv-2-1.1.7.dll`, più la vecchia `libmpv-2.dll`); Rust 1.100.0 msvc, VS Build Tools 2022 e Windows SDK ci sono. Se durante il lavoro servisse comunque un'installazione, la fa lo sviluppatore: il task torna `blocked` con il comando esatto da dargli.
- `cargo` non è nel PATH di Windows, né in quello di Git Bash. Agenti e coder usano sempre il percorso intero: `"$HOME/.cargo/bin/cargo.exe"`.
- Il progetto non è mai stato compilato qui: `target/` non esiste. La prima compilazione dura alcuni minuti e passa da `bash tools/run.sh`.
- `tests/mpv_live_stress_test.rs` ha 8 test e 14 controlli che stampano `SKIP` e fanno `return`: 8 per libmpv, 6 per ffmpeg. Cargo nasconde l'output dei test passati, quindi lo SKIP non si vede.
- La CI Windows ha proprio questo problema: su v1.1.7 gli 8 test risultano passati in 0,65 s in tutto, ma uno solo di loro, quando gira davvero, dura almeno 5,3 s. Sul runner manca ffmpeg. La CI Linux e macOS esegue solo `cargo test --lib` e non tocca questi test.
- Non verificato: lo strumento usato prima dallo sviluppatore riportava 50 test su 50 passati a v1.1.7, a quanto pare su Linux. Su Windows con ffmpeg i 6 test che lo usano potrebbero non essere mai girati: T1 può trovare dei rossi.
- I test non toccano dati reali: config, cache e updater scrivono in cartelle temporanee, i test dell'interfaccia usano `AppMode::MockDemo`, che non salva. Unica traccia: in debug il player scrive `%LOCALAPPDATA%\StreamFast\mpv.log`. I test del player possono far sentire brevi toni audio: è normale.
- Vincoli ereditati: le decisioni di `docs/PRE_PA3_STATE.md`, "Decided, not to be undone"; nessuna nuova dipendenza; nessun refactor; `src/ui.rs` non si divide; testi per lo sviluppatore in italiano semplice; commit piccoli; push solo dello sviluppatore.
- Coder: solo `opencode-go/deepseek`, uno alla volta, mai il coder Claude. Se fallisce: trovare la causa, correggere il brief, ritentare DeepSeek (2 volte); poi `blocked`.

## Rationale

- Il comando unico è `cargo test`, senza script nuovi: basta che i test falliscano quando manca un requisito. Scartati: uno script che controlla prima (si può saltare) e `#[ignore]` (resta verde).
- T1 viene prima di ogni modifica, così un rosso esistente non si confonde con uno creato da noi.
- CI: quando ffmpeg manca il test ora fallisce, quindi il prossimo push renderebbe rossa la CI Windows. Nello stesso cambiamento il passo di test Windows dichiara `STREAMFAST_ALLOW_MISSING_FFMPEG=1`: la CI prova quello che prova oggi, ma l'eccezione è scritta. libmpv mancante fa fallire sempre, anche in CI. Scartato per ora: installare ffmpeg in CI, perché è una dipendenza in più e un esito che si vede solo dopo un push.
- T2 è piccolo e verificabile da un comando: è una buona prima prova reale del coder DeepSeek, se T1 non trova rossi.
- La scheda (T3) viene prima del README (T4), che ne riprende il significato di "verde".

## Interfaces

`tests/mpv_live_stress_test.rs` (R1.1-005):
- `:45 fn has_ffmpeg() -> bool` · `:53 fn run_ffmpeg(args: &[&str])` · `:67 fn wait_for_non_black_frame(player: &mut MpvPlayer, timeout: Duration) -> Option<VideoFrame>` · `:13-43 struct TempDir` (base `STREAMFAST_TEST_TMPDIR` o temp di sistema, rimossa al drop)
- controllo libmpv, 8 volte (`:102 :181 :240 :309 :364 :522 :563 :756`): `let Some(mut player) = MpvPlayer::try_new() else { eprintln!("SKIP: ..."); return; };`
- controllo ffmpeg, 6 volte (`:236 :305 :360 :518 :559 :752`): `if !has_ffmpeg() { eprintln!("SKIP: ffmpeg not installed"); return; }`
- solo libmpv, senza ffmpeg: i test a `:101` e `:180`

`src/player/mpv.rs` (sola lettura in questa fase):
- `:962 pub fn try_new() -> Option<Self>`: `None` senza motivo · `:406 fn load() -> Option<Self>` · `:1239 pub fn loaded_library_path(&self) -> &str`
- `:332 fn candidate_library_paths() -> Vec<String>`, su Windows in ordine: `%LOCALAPPDATA%\StreamFast\libmpv-2-<CARGO_PKG_VERSION>.dll`, `%LOCALAPPDATA%\StreamFast\libmpv-2.dll`, cartella dell'exe, `libmpv-2.dll` e `mpv-2.dll` dal PATH

Nuovi, solo nel file di test (T2; nomi indicativi):
- `fn require_libmpv() -> MpvPlayer`: panic se `try_new()` dà `None`
- `fn ffmpeg_available_or_allowed() -> bool`: `true` se ffmpeg c'è; panic se manca; `false` con riga `SKIP` solo se `STREAMFAST_ALLOW_MISSING_FFMPEG` vale `1`

`.github/workflows/build.yml:89-98`: passo "Run full test suite with real libmpv-2.dll (Windows)", `cargo test --all-targets`.

`src/main.rs:12-13`: `--smoke-test` (apre una finestra vera, non è headless), `--mock-demo` (finestra con server finto); senza opzioni, app normale.

## Cookbook

- (nessuna voce: il cookbook è vuoto)

## Research

- R0-002: cosa prova un test verde e cosa lascia scoperto
- R1.1-005: gli 8 test del player, i controlli, cosa c'è su questo PC e in CI
- R1.1-006: modalità di avvio, errori del README, percorsi, versioni fissate, convenzioni

## Developer decides

- `cargo` nel PATH di Windows: è un'impostazione del PC, quindi la cambia solo lo sviluppatore. Senza, il comando del milestone si scrive `& "$HOME\.cargo\bin\cargo.exe" test`. Consiglio: aggiungere `%USERPROFILE%\.cargo\bin` alla variabile Path dell'utente (Impostazioni di Windows, "Modifica le variabili di ambiente per l'account") prima del milestone. Nessun task lo aspetta.

## Triage

- (none)

## Tasks

- T1 | done | title: Prima esecuzione: lanciare tutti i test su questo PC e correggere quelli rossi | coder: opencode-go/deepseek | files: tests/, src/ (solo se un rosso lo richiede) | verify: "$HOME/.cargo/bin/cargo.exe" test --no-fail-fast | reads: R1.1-005, R0-002 | done-when: tre esecuzioni complete di fila escono con codice 0 e il riepilogo del task riporta numero di test, durata degli 8 del player e causa di ogni rosso corretto
  note: DeepSeek serve solo se c'è un rosso da correggere; lanciare i test e leggere i risultati tocca all'expert.
  Prova che gli 8 girano davvero: un'esecuzione di `cargo test --test mpv_live_stress_test -- --nocapture` senza righe `SKIP`, oltre 5 s in tutto. Controllare che `Cargo.lock` non cambi (`git status`).
  Rosso: prima capire se è instabile (rilanciare il test da solo con `--test-threads=1`), poi un brief e un commit per causa. Mai cancellare un test, allargare una soglia o un timeout per farlo passare: se sembra l'unica via, `question` con le misure. Se la correzione cambia ciò che l'utente vede o tocca una decisione da non annullare, `question`. Più di 3 cause distinte: `question` con la proposta di dividere in altri task.
- T2 | done | title: Niente falsi verdi: i test del player falliscono se manca libmpv o ffmpeg | coder: opencode-go/deepseek | deps: T1 | files: tests/mpv_live_stress_test.rs, .github/workflows/build.yml | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R1.1-005 | done-when: con tutto presente `cargo test` è verde; senza libmpv falliscono 8 test e senza ffmpeg 6, con un messaggio in italiano che dice cosa manca e come rimediare; nessuno SKIP silenzioso resta nel file
  note: modifica piccola e ripetitiva, provata da comandi: adatta a DeepSeek.
  Messaggi: ffmpeg si installa con `winget install Gyan.FFmpeg` e un terminale nuovo; libmpv si ottiene avviando una volta la versione pubblicata di StreamFast, che la estrae in `%LOCALAPPDATA%\StreamFast\`, oppure copiandovi `libmpv-2.dll`.
  Prove senza toccare i file dello sviluppatore, mai rinominare o cancellare la sua DLL: libmpv assente = `LOCALAPPDATA` puntata a una cartella vuota in `.run/1.1/t2/`; ffmpeg assente = PATH senza la cartella di ffmpeg. Con ffmpeg assente e `STREAMFAST_ALLOW_MISSING_FFMPEG=1`: verde con righe `SKIP` visibili in `--nocapture`. Con libmpv assente e la stessa variabile: rosso.
  In `build.yml` solo la variabile sul passo di test Windows (`:89-98`), con un commento che dice perché. La CI si vede solo dopo il push dello sviluppatore: scriverlo nel riepilogo, non dichiararla verde.
- T3 | done | title: Scheda del progetto: riempire i TODO di HOW_WE_WORK.md con dati verificati | coder: opencode-go/deepseek | deps: T2 | files: HOW_WE_WORK.md | verify: C:/Users/97pap/AppData/Local/Programs/Python/Python315/python.exe tools/card.py slice expert | reads: R1.1-006, R1.1-005, R0-002 | done-when: in HOW_WE_WORK.md non resta alcun TODO e ogni comando scritto nella scheda è stato eseguito qui o è segnato come non provato
  note: testo breve con fatti già raccolti: l'expert dà le righe esatte, DeepSeek le applica.
  Contenuto: avvio `cargo run -- --mock-demo` (server finto) e `cargo run` (server vero, solo lo sviluppatore); verde = `cargo test` esce con 0 su Windows, 8 test del player compresi, con il numero contato in T1; modalità (`--lib` su Linux/macOS, `--smoke-test` apre una finestra); percorso intero di cargo in Git Bash; percorsi di dati, file generati e scritti a mano; versioni fissate (nessun file toolchain, libmpv della CI non fissata); 4-6 convenzioni reali (testi UI in italiano, commenti in inglese, `Result<T, String>`, thread più `WorkerMsg`, test `test_<comportamento>`).
  Oracoli: libmpv vera per il player; `src/fixtures.rs` e `src/mock_server.rs` sono dati finti senza origine dichiarata, non un oracolo: dirlo. Righe segnaposto senza contenuto reale (strumento di progetto, skill) si tolgono. `docs/ops/INDEX.md` non esiste: la riga delle versioni non deve rimandarci. Toccare solo le righe del progetto, non quelle di PA3; limite 10.000 caratteri.
- T4 | done | title: README corretto: citare libmpv come player principale e come lanciare i test | coder: opencode-go/deepseek | deps: T3 | files: README.md | verify: grep -n -i -E "libmpv|cargo test|ffmpeg" README.md | reads: R1.1-006 | done-when: il README cita libmpv come player principale con quello nativo di riserva, spiega `cargo test` e i suoi requisiti, e nessuna delle righe false elencate in R1.1-006 resta
  note: correzioni di testo puntuali, elenco già pronto: adatte a DeepSeek.
  Righe da correggere, ognuna ricontrollata sul codice prima: `:3` solo player nativi; `:8-10` nomi dei file pubblicati (confrontare con i passi di upload di `build.yml`); `:20-21` smoke test "headless", ma apre una finestra; `:23` "Start Mock", il pulsante è "Demo Mock"; `:29-36` requisiti per sistema senza libmpv; `:44` una build Windows locale senza `assets/libmpv-2.dll` non incorpora libmpv. Aggiungere una breve sezione sui test. Il README resta in inglese; solo le righe necessarie, niente riscrittura.
- T5 | done | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/1.1/ | coder: none | deps: T4 | done-when: ciò che serve ancora al progetto da .run/1.1/ è al suo posto nel repo, e un'ultima esecuzione di `cargo test` è verde
  Nessuna ricerca copre questo task: è il controllo di chiusura. Non cancellare `target/` (ignorata da git, serve alle prossime fasi).

## Risks

- Rossi veri alla prima esecuzione su Windows, per esempio HEVC 10 bit o video ruotato: li trova T1; oltre 3 cause si torna dallo sviluppatore.
- Test instabili: gli 8 girano in parallelo e hanno limiti di tempo (risposta sotto 250 ms, primo fotogramma entro 6-8 s). Rilevazione: tre esecuzioni di fila. Durante i test meglio non avviare altri lavori pesanti.
- Primo uso reale di DeepSeek: finora è stato provato solo il collegamento. Un errore di collegamento o di brief compare al primo lancio; la regola è correggere, ritentare 2 volte, poi `blocked`.
- libmpv di questo PC viene dalla versione pubblicata, quella della CI è l'ultima disponibile e non è fissata: possono comportarsi in modo diverso. T1 annota il percorso della DLL usata.
- Al cambio di versione (fase 1.4) `libmpv-2-1.1.7.dll` non corrisponde più al nome cercato e i test usano la vecchia `libmpv-2.dll`: scriverlo nella scheda (T3).
- La modifica a `build.yml` si prova davvero solo al prossimo push.

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-29 router: T2 next -> done
- 2026-12-29 router: T3 next -> done
- 2026-12-29 router: T4 next -> done
- 2026-12-29 router: T5 next -> done
