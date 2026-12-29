# Phase history

Built by `tools/phaseend_index.py history` from the PhaseEnds and rebuilt at each close; never edited by hand. Each phase's PhaseEnd holds the rest.

## Phases

- 1.1 | 2026-12-29 | Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso | Fase 1.1 (Controllo di base) chiusa su conferma dello sviluppatore.
- 1.2 | 2026-12-29 | Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla | Fase 1.2 (Ultima versione) chiusa su conferma dello sviluppatore.
- 1.3 | 2026-12-29 | Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti | Fase 1.3 (Pezzi scollegati) chiusa su conferma dello sviluppatore.

## This generation's recaps (1, newest first)

### 1.3: Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti (2026-12-29)

Fase 1.3 (Pezzi scollegati) chiusa su conferma dello sviluppatore. Casella "Etichette sui poster" nascosta (codice TMDB e config restano); volume salvato applicato; errori del server in frasi italiane fisse senza indirizzi né password, mostrati in cataloghi, Continua a guardare, scheda, versioni e azioni sui titoli; posizione salvata sull'episodio giusto; "Aggiorna" scarica davvero; dieci lingue preferite riconosciute. `cargo test`: 117 passati, nessun avviso. Codice di opencode-go/deepseek. Non provato su server vero né guardato in finestra. Fuori ambito, da valutare: su indirizzi non /jellyfin preferito/visto/voto/rimozione riportano successo senza chiamare il server; righe catalogo identificate dal solo id; lingue indicate solo nel titolo non elencate.

### 1.2: Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla (2026-12-29)

Fase 1.2 (Ultima versione) chiusa su conferma dello sviluppatore. L'app ricorda per profilo e titolo l'ultima versione (solo `version_id` e `release`, mai URL); Continua a guardare parte subito con quella, altrimenti si apre l'elenco con la riga evidenziata; "Disconnetti" la cancella. `cargo test`: 77 passati. Codice di opencode-go/deepseek (un solo errore, in T3, trovato dall'expert e corretto al secondo giro). Non dimostrato dai test: identificativi stabili sul server AIOStreams vero (riverificare in 1.4). Rimandato a 1.3: posizione inviata alla serie invece che all'episodio dopo cambio versione, "Aggiorna" che non ricarica, 2 avvisi in src/ui.rs.

### 1.1: Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso (2026-12-29)

Fase 1.1 (Controllo di base) chiusa su conferma dello sviluppatore. `cargo test`: 50 passati su Windows, compresi gli 8 del player, che ora falliscono (non saltano) se mancano libmpv o ffmpeg; in CI `STREAMFAST_ALLOW_MISSING_FFMPEG=1` dichiara l'assenza di ffmpeg (effetto visibile solo dopo il push). Scheda progetto senza TODO, README corretto (nomi pacchetti Linux/macOS non provati). Il codice è stato scritto da opencode-go/deepseek, al primo tentativo. Aperto: 2 avvisi in src/ui.rs (righe 2020, 2129) diventeranno errori in una futura Rust, proposta: correggerli in 1.3; `cargo` non nel PATH di Windows; l'avvio normale dell'app cancella le DLL libmpv di altre versioni e streamfast-prev.old.
