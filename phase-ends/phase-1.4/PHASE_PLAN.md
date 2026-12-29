# Phase 1.4 — Prova reale: verificare l'app sull'istanza vera e preparare la versione 1.2.0        (implements GENERATION_PLAN.md phase 1.4)
Milestone: lo sviluppatore ha completato la lista di sette prove sulla propria istanza (accesso, profilo, catalogo, riproduzione, ripresa dell'ultima versione, un errore di rete) e la versione 1.2.0 è pronta: resta solo la riga `! git push origin main v1.2.0`, che lancia lui
Approved: 2026-12-29   Planner: claude-opus-5-6/high   Plan-hash: 52a43a548f89f980aacb87727c74957f4226e0f5bc09a11db09c8bb55fcdc8f5

## Context

Situazione letta nel repo il 2026-12-29 (commit `243ed20`):

- Ultima fase della generazione. Le fasi 1.1-1.3 sono verdi (`cargo test`: 117 passati) ma provate solo con il server finto: nessuno ha ancora guardato la nuova app in finestra né sull'istanza vera (R1.4-002).
- Lo sviluppatore vuole arrivare alla build finale con pochi passi e pochi messaggi. Questo chiude la domanda aperta R18 (fermarsi dopo la 1.3): si va avanti.
- L'ultima release è v1.1.7. `main` è avanti di 93 commit su `origin/main` e la CI non li ha mai eseguiti.
- La release nasce dal push del tag: `.github/workflows/build.yml` compila per tre sistemi e allega i file. Un test rosso in CI blocca la release. Oggi la pagina della release non ha note: il passo `Attach to GitHub Release` passa solo `files` (R1.4-001).
- Una build locale non contiene libmpv, perché `assets/libmpv-2.dll` manca. Si avvierebbe con la `libmpv-2.dll` senza numero di `%LOCALAPPDATA%\StreamFast`, non con quella che ricevono gli utenti (R1.4-001).
- Vincoli ereditati: decisioni di `docs/PRE_PA3_STATE.md`, "Decided, not to be undone"; nomi dei file di release invariati; nessuna nuova dipendenza, nessuna funzione nuova; testi dell'app in italiano; push solo dello sviluppatore.
- Coder: solo `opencode-go/deepseek`. Se fallisce: trovare la causa, correggere il brief, ritentare DeepSeek (2 volte); poi `blocked`.
- `cargo` negli script degli agenti è `"$HOME/.cargo/bin/cargo.exe"`.

### Lista delle prove (T2 la presenta così, con il percorso dell'exe in cima)

Chiudi la vecchia StreamFast e apri quella nuova. Per ogni punto basta rispondere "ok" oppure dire che cosa hai visto.

1. Accesso e profilo: l'app si apre già collegata alla tua istanza, senza chiedere di nuovo la password. Passa a un altro profilo e torna al tuo.
2. Catalogo: nella Home ci sono tutte le righe che ti aspetti, sia di film sia di serie, con il nome giusto. I testi si leggono bene.
3. Impostazioni: si aprono bene e "Etichette sui poster" non c'è più. Porta "Volume iniziale" a 35%.
4. Film: apri un film e scegli una versione che non sia la prima, se puoi una Dolby Vision o HDR. Video, audio e colori sono normali. Guardane un paio di minuti, poi chiudi il video.
5. Serie: avvia un episodio, cambia versione mentre guardi, vai avanti qualche minuto e chiudi. In "Continua a guardare" c'è quell'episodio e riparte da dove eri.
6. Chiudi e riapri l'app. Il film del punto 4, da "Continua a guardare", riparte con la stessa versione e il volume è al 35%. Nell'elenco delle versioni quella riga porta la scritta "Ultima versione".
7. Errore di rete: con l'app aperta stacca la rete, poi apri un film e una serie mai aperti prima. Entro circa mezzo minuto compare una frase rossa che comincia con "Impossibile caricare". Con il tasto destro su un titolo scegli "Aggiungi ai preferiti": compare un avviso in basso. Ricollega la rete.

## Rationale

- Il numero di versione cambia prima delle prove (T1): così lo sviluppatore prova proprio la 1.2.0 e, se va tutto bene, non serve una seconda build né una seconda prova.
- 1.2.0 e non 1.1.8: c'è una funzione nuova che l'utente nota (l'ultima versione ricordata) e cambiano molti messaggi. L'app confronta i numeri: chi ha la 1.1.7 riceve l'aggiornamento.
- La build di prova incorpora la libmpv della 1.1.7 pubblicata: stesso percorso di avvio della versione che arriverà agli utenti.
- Una sola fermata, in T2. Il task per i difetti non esiste in anticipo: se una prova fallisce, Claude aggiunge dopo T2 (`plan_edit.py add-task --after`) un task `review: yes` per difetto o gruppo di difetti vicini, con coder DeepSeek, un test che prima fallisce e poi passa, la nuova build allo stesso percorso e la richiesta di riprovare solo quel punto. T3 parte dopo. Se va tutto bene non c'è nessun passo in più.
- Un difetto si corregge qui solo se rompe una delle sette prove. Il resto va alla prossima generazione.
- Le note stanno in `RELEASE_NOTES.md` e la CI le mette nella pagina della release con `body_path`: una riga nel workflow, nessun passo manuale su GitHub.
- Dentro le sette prove stanno anche le verifiche rimaste da Antigravity (colori Dolby Vision/HDR al 4, font al 2, Impostazioni al 3) e gli id di catalogo ripetuti fra film e serie (2). Le lingue a tre lettere e i Top 10, spenti di base, restano fuori dalla lista: i test coprono le prime e i secondi non sono cambiati.
- Il tag si crea dopo le prove (T3) e solo in locale. I commit successivi (pulizia, chiusura della fase) entrano nel push di `main` senza spostare il tag.

## Interfaces

Numero di versione, quattro punti scritti a mano o da cargo (R1.4-001):

- `Cargo.toml:3` `version = "1.1.7"`
- `Cargo.lock:2881-2882` `name = "streamfast"` / `version = "1.1.7"` (lo riscrive cargo)
- `.github/workflows/build.yml:150` `CFBundleVersion` e `:152` `CFBundleShortVersionString`, entrambi `<string>1.1.7</string>`
- Tutto il resto legge `env!("CARGO_PKG_VERSION")`; nessun test contiene il numero attuale.

Workflow:

- `.github/workflows/build.yml:179-183`: `softprops/action-gh-release@v2`, `with:` contiene solo `files: ${{ matrix.raw_file }}`; si aggiunge `body_path: RELEASE_NOTES.md`
- `:89-101` test Windows in CI: `cargo test --all-targets` con `STREAMFAST_ALLOW_MISSING_FFMPEG=1`; `:62-63` Linux e macOS: `cargo test --lib`
- Partenza: push su `main` e push di un tag `v*` fanno due esecuzioni; solo quella del tag pubblica

libmpv e avvio su Windows:

- `build.rs:25-33`: se `assets/libmpv-2.dll` esiste imposta `cfg(embedded_libmpv)`; `rerun-if-changed` c'è già (`:5`); il file è in `.gitignore:7`
- `src/player/mpv.rs:915` `pub fn ensure_embedded_libmpv()` scrive `%LOCALAPPDATA%\StreamFast\libmpv-2-<versione>.dll`
- `src/player/mpv.rs:332` `fn candidate_library_paths() -> Vec<String>`: file con versione, poi `libmpv-2.dll` nella stessa cartella, poi cartella dell'exe, poi PATH
- `src/updater.rs:156` `pub fn cleanup_old_files()`, chiamata a ogni avvio (`src/main.rs:11`): cancella le libmpv di altre versioni e `streamfast-prev.old`
- `src/updater.rs:76` `pub fn check_for_update() -> Result<Option<UpdateInfo>, String>`: una build con numero più alto della release non si aggiorna né torna indietro
- `src/main.rs:12-13`: opzioni `--smoke-test` e `--mock-demo`

## Cookbook

- C0001: simulare l'assenza di ffmpeg, come nella CI Windows (T2)
- C0004, C0006, C0007, C0008: modelli di test per eventuali difetti trovati nelle prove

## Research

- R0-002: che cosa prova un test verde e che cosa no
- R1.4-001: numero di versione, libmpv, aggiornamento automatico, workflow di release
- R1.4-002: verifiche rimaste dalle fasi 1.1-1.3, testi esatti, materiale per le note

## Developer decides

- `github.com/marcopepsicola/StreamFast` è pubblico: il push di `main` pubblica anche i file di lavoro (piani, riassunti, note delle fasi, nome utente del PC nei percorsi). Consiglio: va bene così. Una ricerca per modelli di chiavi e indirizzi non ha trovato segreti, e T3 confronta i commit con i dati veri dell'istanza prima di dare la riga di push. Rendere privato il repo bloccherebbe gli aggiornamenti dell'app.

## Triage

- I1: T2 -- cargo nel Path è un'azione dello sviluppatore: T2 gli dà la riga pronta nella stessa fermata delle prove
- P1.3-1: drop -- il testo è "nothing": il task T8 della fase 1.3 non lasciava lavoro in sospeso

## Tasks

- T1 | done   | title: Versione 1.2.0: aggiornare il numero nei quattro punti e scrivere le note di rilascio | coder: opencode-go/deepseek | files: Cargo.toml, Cargo.lock, .github/workflows/build.yml, RELEASE_NOTES.md, HOW_WE_WORK.md | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R1.4-001, R1.4-002 | done-when: i quattro punti dicono 1.2.0 e una ricerca di `1.1.7` in quei file non trova la versione dell'app, il passo della release usa `body_path: RELEASE_NOTES.md`, le note descrivono in italiano semplice le novità dalla 1.1.7 e `cargo test` è verde
  note: modifiche piccole e meccaniche in punti già noti: adatta a DeepSeek.
  Il testo delle note lo decide l'expert e lo dà nel brief: 8-10 righe per chi usa l'app, dalla sezione 1 di R1.4-002, senza parole tecniche né id di task. Ogni riga descrive un comportamento che l'expert ha ritrovato nel codice o nel riassunto del task.
  In `HOW_WE_WORK.md`: `RELEASE_NOTES.md` fra i file scritti a mano e, accanto alla versione, che le note si riscrivono a ogni release.
- T2 | done   | title: Prova sull'istanza vera: costruire l'app definitiva e farla provare allo sviluppatore | coder: none | deps: T1 | review: yes | verify: STREAMFAST_ALLOW_MISSING_FFMPEG=1 "$HOME/.cargo/bin/cargo.exe" test --all-targets | reads: R1.4-001, R1.4-002, R0-002 | done-when: `target/release/streamfast.exe` 1.2.0 con libmpv incorporata supera `--smoke-test` in cartelle temporanee, i test sono verdi anche nelle condizioni della CI Windows, e lo sviluppatore ha risposto a ognuna delle sette prove del Context
  note: nessun codice da scrivere: build, controllo e lista.
  Build: copiare `%LOCALAPPDATA%\StreamFast\libmpv-2-1.1.7.dll` in `assets/libmpv-2.dll`, poi `cargo build --release` con `tools/run.sh` e tempo massimo alto. Se quel file manca, prendere la DLL come fa il workflow (`:65-87`).
  Smoke test: `LOCALAPPDATA` e `APPDATA` su cartelle sotto `.run/1.4/`, senza aggiungere al PATH la cartella vera: deve bastare la libmpv incorporata. Controllare che compaia `libmpv-2-1.2.0.dll`, poi cancellare le cartelle. Condizioni della CI: ffmpeg nascosto come in C0001.
  Nessun agente avvia l'app con le cartelle vere né apre `config.json`: accesso e prove sono dello sviluppatore.
  Fermata, un solo messaggio breve: percorso completo dell'exe, le sette prove del Context, e in fondo la riga per il Path (I1), facoltativa e in PowerShell, che aggiunge `%USERPROFILE%\.cargo\bin` al Path utente senza toccare le altre voci. Se è già presente, non chiederlo. `cargo` funziona solo nei terminali aperti dopo.
  Avvisare che il primo avvio cancella le libmpv vecchie e `streamfast-prev.old`: è normale, la 1.1.7 installata si ricrea la sua.
  Nel riassunto: una riga per prova con le parole dello sviluppatore. Una prova non fatta si scrive "non fatta", mai "ok".
- T5 | done | pa-expert | coder: opencode-go/deepseek | title: Difetti della prova: il progresso non si salva (film ed episodio ripartono da capo) e l'app ha richiesto di nuovo l'accesso | files: src/ui.rs,src/aiostreams.rs,src/config.rs | done-when: la causa del progresso perso è trovata nel codice (anche se preesistente a 1.1.7), corretta e coperta da un test che prima falliva: chiudendo il video o l'intera app, riaprendo e cliccando da Continua a guardare si riparte dal punto salvato, film ed episodio; il riassunto dice perché è servito rifare l'accesso, con correzione se è un difetto dell'app; cargo test verde | verify: "$HOME/.cargo/bin/cargo.exe" test | reads: R0-003 | deps: — | est-ctx: — | review: no | wait-for: —
- T6 | done | pa-expert | coder: none | title: Riprova sull'istanza vera: ricostruire l'exe 1.2.0 e far ripetere allo sviluppatore le prove fallite (accesso e progresso) | files: — | done-when: exe ricostruito dal codice corretto, smoke test ok, e lo sviluppatore ha detto se alla riapertura non serve l'accesso e film ed episodio ripartono dal punto giusto | verify: — | reads: — | deps: — | est-ctx: — | review: yes | wait-for: —
- T3 | done   | title: Release pronta: creare il tag v1.2.0 e preparare la riga di push | coder: none | deps: T2 | verify: git show --stat v1.2.0 | reads: R1.4-001 | done-when: nessuna prova del Context è rimasta fallita, `cargo test` è verde sul commit con il tag, il tag locale `v1.2.0` esiste con numero e note coerenti, il controllo dei dati privati dà zero risultati e il riassunto contiene la riga `! git push origin main v1.2.0`
  note: due comandi e un controllo, nessun codice.
  Se dopo T2 sono state fatte correzioni, prima del tag aggiornare le note e verificare che l'ultima build provata venga dallo stesso codice (`git diff` vuoto su `src/`, `build.rs`, `Cargo.*` fra i due commit).
  Dati privati: uno script sotto `.run/1.4/` legge `config.json` e cerca indirizzo dell'istanza, uuid e password nei commit di `origin/main..HEAD`, messaggi compresi. Stampa solo quante volte compaiono, mai i valori. Se il numero non è zero: `blocked`, senza riga di push.
  Tag annotato, solo locale. Il push lo fa lo sviluppatore dopo la chiusura della fase.
- T4 | done   | title: Pulizia della fase: spostare ciò che serve ancora fuori da .run/1.4/ | coder: none | deps: T3 | done-when: ciò che serve ancora al progetto da .run/1.4/ è al suo posto nel repo, `assets/libmpv-2.dll` è stata tolta e il tag `v1.2.0` è ancora sul commit di T3
  Nessuna ricerca copre questo task: è il controllo di chiusura. Non cancellare `target/`: contiene l'exe provato.

## Risks

- Gli id delle versioni potrebbero cambiare fra un avvio e l'altro sull'istanza vera: la prova 6 fallirebbe. È il difetto più probabile e tocca la funzione principale della 1.2; partire da R1.2-001 e R1.2-002.
- Righe e errori dei cataloghi usano solo l'id: se un film e una serie hanno lo stesso id, nella Home manca una riga o l'errore cita il catalogo sbagliato (R1.4-002). Si corregge solo se si vede nella prova 2.
- La CI non ha mai eseguito questi 93 commit, e Linux e macOS non si possono provare su questo PC. T2 copre solo le condizioni di Windows. Se la CI fallisce dopo il push, la release 1.2.0 non riceve tutti i file: si corregge e si pubblica 1.2.1, senza spostare un tag già pubblicato.
- La CI scarica l'ultima libmpv disponibile, che può essere più nuova di quella provata qui. Era già così per le release precedenti.
- Dopo il push Claude può controllare in sola lettura l'esito con `gh run list` e `gh release view v1.2.0`. Non fa parte del milestone, che finisce alla riga pronta.
- Fuori ambito, noti: su indirizzi senza `/jellyfin` preferito, visto, voto e rimozione dicono "riuscito" senza chiamare il server. Se l'istanza dello sviluppatore è di quel tipo, la seconda metà della prova 7 non mostra l'avviso. Le lingue scritte solo nel titolo non vengono elencate.

## Changes
- 2026-12-29 router: T1 next -> done
- 2026-12-29 router: T2 next -> done
- 2026-12-29 planner: added T5 — Difetti della prova: il progresso non si salva (film ed episodio ripartono da capo) e l'app ha richiesto di nuovo l'accesso
- 2026-12-29 planner: added T6 — Riprova sull'istanza vera: ricostruire l'exe 1.2.0 e far ripetere allo sviluppatore le prove fallite (accesso e progresso)
- 2026-12-29 router: T5 next -> done
- 2026-12-29 router: T6 next -> done
- 2026-12-29 router: T3 next -> done
- 2026-12-29 router: T4 next -> done
