# Generation 1 — Completare la 1.1.7

Goal: StreamFast fa davvero tutto quello che la 1.1.7 mostra o annuncia, e un controllo locale affidabile lo dimostra prima di ogni release.
Done-criteria: un solo comando dice se l'app è sana, senza test saltati che risultano verdi; l'ultima versione scelta viene ricordata e riusata; nessuna opzione o messaggio resta scollegato; una nuova versione provata sull'istanza reale è pronta da pubblicare.

## Phases

- 1.1 Controllo di base: rendere affidabili i test in locale e completare la scheda del progetto | milestone: un solo comando esegue tutti i test su questo PC, compresi gli 8 del player con libmpv e ffmpeg veri, e se manca uno dei due lo segnala invece di risultare verde | scope: prima esecuzione completa dei test e correzione di ciò che risulta rosso; gli 8 test di `tests/mpv_live_stress_test.rs` che oggi stampano SKIP e passano; i `TODO` di `HOW_WE_WORK.md` (comando di avvio, significato di "verde", percorsi, convenzioni); `README.md`, che non cita libmpv. Nessuna modifica alle funzioni dell'app. Ricerca: R0-002 | depends: — | status: closed | phase-end: phase-ends/PhaseEnd_Phase1.1.md
- 1.2 Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla | milestone: scelgo una versione, chiudo e riapro l'app, e lo stesso film o episodio riparte con quella versione; se non esiste più, si apre l'elenco delle versioni | scope: collegare `load_last_versions`, `save_last_versions` e `pick_last_or_first`, oggi senza chiamate, ai punti in cui parte la riproduzione (`load_streams`, `StreamsLoaded`, `open_and_play` in `src/ui.rs`); memoria separata per profilo, come Continua a guardare; mai salvare l'URL, che può contenere il token; dati AIOStreams nel server finto, così i test coprono il percorso. Ricerca: R0-003 | depends: 1.1 | status: closed | phase-end: phase-ends/PhaseEnd_Phase1.2.md
- 1.3 Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti | milestone: ogni opzione nelle Impostazioni ha un effetto visibile e, se il server non risponde, cataloghi, stagioni, episodi e versioni mostrano un messaggio in italiano invece di una lista vuota | scope: nascondere la casella "Etichette sui poster", che salva un valore mai letto (codice TMDB e valore in config restano: le etichette sono della prossima generazione); versione 0.3.0 fissa in `JF_AUTH_HEADER`; errori scritti in `status_text`, mai mostrato, o in `error_text`, mostrato solo nel login; avviso quando preferito, visto, mi piace o rimozione da Continua a guardare falliscono. I `config.json` esistenti devono continuare a caricarsi. Ricerca: R0-003, R0-004 | depends: 1.1 | status: closed | phase-end: phase-ends/PhaseEnd_Phase1.3.md
- 1.4 Prova reale: verificare l'app sull'istanza vera e preparare la nuova versione | milestone: lo sviluppatore completa una breve lista di prove sulla propria istanza (accesso, profilo, catalogo, riproduzione, ripresa dell'ultima versione, un errore di rete) e la nuova versione è pronta per il suo push | scope: lista di prove, correzione dei difetti trovati, numero di versione nei quattro punti (`Cargo.toml`, `Cargo.lock`, due in `.github/workflows/build.yml`), note di rilascio. Nessuna funzione nuova. Ricerca: R0-002 | depends: 1.2, 1.3 | status: closed | phase-end: phase-ends/PhaseEnd_Phase1.4.md

## Ordering rationale

- 1.1 viene prima perché oggi un verde locale può non aver provato il player, e i test non risultano ancora eseguiti su questo PC. Le fasi dopo hanno bisogno di un punto di partenza noto.
- 1.2 precede 1.3 perché è la funzione annunciata nella 1.1.7 che l'utente nota di più. Le due fasi non dipendono l'una dall'altra e si possono scambiare.
- 1.4 è una fase a sé: il server finto non sostituisce l'istanza reale, e l'accesso con la password resta allo sviluppatore.

## Standing constraints

- Le decisioni elencate in `docs/PRE_PA3_STATE.md`, sezione "Decided, not to be undone", restano valide: player libmpv, rendering, Continua a guardare per profilo, nomi dei file di release.
- Nessuna nuova dipendenza, nessun refactor non richiesto. `src/ui.rs` (7.610 righe) non si divide in questa generazione.
- Passi piccoli, una modifica alla volta, spiegata in breve e in italiano. Anche i testi dell'app restano in italiano.
- I test non usano mai la password o l'istanza reale. Nessun token o password in log, cache o commit.
- Windows è la piattaforma provata a mano. Linux e macOS sono coperti solo dalla CI, che lì esegue `cargo test --lib`, più lo smoke test su macOS.
- Solo lo sviluppatore fa push e pubblica i tag.

## Developer decides

- Ripresa (1.2): da Continua a guardare, partire subito con l'ultima versione o aprire l'elenco con quella evidenziata? Consiglio: partire subito; altrove l'elenco si apre con l'ultima versione evidenziata, e l'opzione di avvio automatico usa quella al posto della prima.
- TMDB ed "Etichette sui poster" (1.3): DECISO 2026-12-29: etichette in fondo ai poster ("Nuova uscita", "Nuovi episodi", "Dal regista X", "Con X") nella prossima generazione; ora la casella si nasconde e il codice resta.
- Errori visibili (1.3): non erano tra i lavori aperti, li ha trovati la ricerca. Consiglio: includerli, perché i messaggi in gran parte esistono già nel codice ma non compaiono.
- Aggiornamento automatico: oggi l'app installa il file scaricato controllando solo che non sia vuoto. Consiglio: rimandare alla prossima generazione; se lo si vuole ora, diventa una fase a sé prima della prova reale.

## Out of this generation

- Controllo di integrità dell'aggiornamento automatico (R0-002): rimandato, salvo scelta diversa qui sopra.
- Password dell'istanza in chiaro in `config.json` (R0-002): proteggerla richiede una scelta diversa per ogni sistema operativo; da valutare insieme all'aggiornamento automatico.

- Etichette TMDB sui poster (`poster_labels_enabled`, `fetch_tmdb_credentials`): prossima generazione.

## Research

- R0-002: cosa provano i test e la CI, versioni, aggiornamento, configurazione.
- R0-003: ultima versione e TMDB, firme e punti di chiamata. Correzione verificata nel codice: `version_id` e `release` arrivano anche dalle risposte Jellyfin, quando contengono i dati AIOStreams (`src/aiostreams.rs:1299-1300`).
- R0-004: pezzi scollegati, errori nascosti, struttura di `src/ui.rs`.

## Changes
- 2026-12-29: 1.3 non rimuove piu' TMDB; casella nascosta, etichette alla prossima generazione (decisione dello sviluppatore).
- 2026-12-29 router: phase 1.1 status -> closed
- 2026-12-29 router: phase 1.2 status -> closed
- 2026-12-29 router: phase 1.3 status -> closed
- 2026-12-29 router: phase 1.4 status -> closed
