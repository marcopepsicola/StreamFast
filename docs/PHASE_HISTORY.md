# Phase history

Built by `tools/phaseend_index.py history` from the PhaseEnds and rebuilt at each close; never edited by hand. Each phase's PhaseEnd holds the rest.

## Phases

- 1.1 | 2026-12-29 | Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso | Fase 1.1 (Controllo di base) chiusa su conferma dello sviluppatore.
- 1.2 | 2026-12-29 | Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla | Fase 1.2 (Ultima versione) chiusa su conferma dello sviluppatore.
- 1.3 | 2026-12-29 | Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti | Fase 1.3 (Pezzi scollegati) chiusa su conferma dello sviluppatore.
- 1.4 | 2026-12-29 | Prova reale: verificare l'app sull'istanza vera e preparare la versione 1.2.0 | Fase 1.4 (Prova reale), ultima della generazione 1, chiusa su conferma dello sviluppatore.
- 2.1 | 2026-12-29 | Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, senza Live TV | Fase 2.1 (Cataloghi completi) chiusa su conferma dello sviluppatore.
- 2.2 | 2026-12-30 | Ripresa affidabile: far partire subito il video, salvare il punto e verificare gli aggiornamenti | Fase 2.2 (Ripresa affidabile) chiusa su richiesta dello sviluppatore prima della sua prova: "chiudi la 2.2 e inizia a fare altro, ti dico dopo io".
- 2.3 | 2026-12-30 | Loghi e immagini: mostrare il logo del titolo e le immagini orizzontali giuste, presto | Fase 2.3 (Loghi e immagini) chiusa su conferma dello sviluppatore.
- 2.4 | 2026-12-30 | Stile e Home: creare lo stile comune e i pulsanti disegnati, poi rifare la Home | Fase 2.4 (stile e Home) chiusa su conferma dello sviluppatore.
- 2.5 | 2026-12-31 | Stile ovunque: portare ogni altra schermata allo stile della nuova Home, impostazioni a tutta finestra | Fase 2.5 (stile ovunque) chiusa su richiesta dello sviluppatore ("Ora non posso controllare chiudi la fase").
- 2.6 | 2026-12-31 | Badge delle versioni: stile del gist, tutte le lingue e scelta di quali vedere | Fase 2.6 (badge delle versioni) chiusa su conferma dello sviluppatore.
- 2.7 | 2027-01-01 | Etichette sui poster: al massimo una scritta breve per poster, con regole scritte e una casella che le spegne | Fase 2.7 (etichette sui poster) chiusa su conferma dello sviluppatore.

## This generation's recaps (2, newest first)

### 2.7: Etichette sui poster: al massimo una scritta breve per poster, con regole scritte e una casella che le spegne (2027-01-01)

Fase 2.7 (etichette sui poster) chiusa su conferma dello sviluppatore. Sui poster c'è al massimo un'etichetta con icona disegnata, in quest'ordine: Nuova uscita, Nuova stagione, Nuovi episodi, Vincitore Oscar, Candidato Oscar, Di tendenza, Dal regista, Con, Miniserie; si spengono da Impostazioni, Badge. In Badge si scelgono le lingue audio e dei sottotitoli mostrate sulle versioni. Nel player c'è una voce per lingua con la traccia migliore, e i forzati a parte. 1277 test verdi; exe di prova in target/trial-2.7d/. La fase non pubblica nulla. Non provati sulla sua istanza: etichette nuove e player; le etichette nuove nemmeno con il TMDB vero. Aperti: Nuova stagione, Di tendenza e Miniserie richiedono la chiave TMDB; l'elenco Oscar incluso può mancare di qualche titolo; commento audio e secondo sottotitolo della stessa lingua non più selezionabili; correzione Linux e macOS da fare prima della prossima release; riproduzione automatica adatta alla connessione per dopo.

### 2.6: Badge delle versioni: stile del gist, tutte le lingue e scelta di quali vedere (2026-12-31)

Fase 2.6 (badge delle versioni) chiusa su conferma dello sviluppatore. L'app riconosce le 53 voci di lingua di AIOStreams; la finestra delle versioni ha i badge nello stile del suo gist, con "?" ambra per i dati dedotti, e non scrive più "0 versioni" mentre cerca; in Impostazioni, Badge, si scelgono i gruppi (di partenza Lingue, Sottotitoli, Risoluzione, HDR, Dimensione). Il filtro trova anche i badge nascosti. cargo test: 1018 passati, con dati finti; exe di prova in target/trial-2.6/. Lo sviluppatore ha approvato i badge senza cambiare la scelta iniziale; non ha riferito l'esito delle cinque prove sull'istanza. APERTI: release 1.4.0 pubblicata solo per Windows (un test di saved_start fallito in CI su Linux e uno diverso su macOS, rilancio proposto e non ancora deciso); badge "Cache" spento, non ha detto se lo rivuole.

### 2.5: Stile ovunque: portare ogni altra schermata allo stile della nuova Home, impostazioni a tutta finestra (2026-12-31)

Fase 2.5 (stile ovunque) chiusa su richiesta dello sviluppatore ("Ora non posso controllare chiudi la fase"). Tutte le schermate hanno lo stile della Home, approvato su 70 immagini prima e dopo; impostazioni a tutta finestra. Aggiunti in fase: ricerca istantanea, avvio con profili e Home da disco, serie che si apre sull'episodio raggiunto, un flusso preparato dalla scheda, locandine e schede che crescono con la finestra, correzioni a menu col tasto destro, Continua a guardare e barra di avanzamento, ricerca su TMDB con filtri personalizzabili e scelta della fonte. 944 test verdi. Lo sviluppatore ha provato sulla sua istanza l'exe 2.5b (sette prove OK). NON provati da lui: filtri personalizzabili (exe 2.5c) e scelta della fonte (exe 2.5d), coperti solo da server finti. Aperti: schede di Continua a guardare piccole in 2K; test player test_mpv_ended_replay_and_edge_regressions fallito a tratti; permessi run.sh e cat di DeepSeek senza risposta. Ha chiesto di pubblicare la release e iniziare la 2.6.

### 2.4: Stile e Home: creare lo stile comune e i pulsanti disegnati, poi rifare la Home (2026-12-30)

Fase 2.4 (stile e Home) chiusa su conferma dello sviluppatore. La Home e la barra in alto dell'app sono quelle dell'anteprima approvata (accento rosso), con componenti e colori in theme.rs e widgets; icone disegnate al posto dei caratteri. Film e Serie chiedono i titoli successivi fino alla fine e i cataloghi falliti vengono riprovati; righe e locandine si chiedono prima. A scorrimento molto veloce restano molti vuoti. cargo test: 605 passati, solo con server finti. Exe di prova in target/trial-2.4/ (mostra 1.3.0, non si pubblica). APERTO: lo sviluppatore non ha riferito l'esito dei sei punti di prova di T8; non sono provati l'istanza vera, le locandine più leggere (solo indirizzi tipo TMDB), i titoli successivi sul server vero né uno schermo oltre il 100%. Gli interni di ricerca, impostazioni, scheda e finestre passano allo stile nuovo nella 2.5.

### 2.3: Loghi e immagini: mostrare il logo del titolo e le immagini orizzontali giuste, presto (2026-12-30)

Fase 2.3 (Loghi e immagini) chiusa su conferma dello sviluppatore. Banner e scheda mostrano il logo del titolo intero e in proporzione, altrimenti il nome; "Continua a guardare" mostra l'immagine dell'episodio o quella orizzontale del film, mai il poster; ciò che l'istanza non manda arriva da TMDB con la chiave di chi la usa, letta a ogni connessione e tenuta solo in memoria; le Informazioni dicono se la chiave c'è e citano TMDB; una sola coda per le immagini (massimo 6 insieme, cache 300 MB); il token non va più ad altri siti né su disco. Versione 1.3.0 preparata (exe in target/trial-2.3/), non etichettata né pubblicata. cargo test: 480 passati, 1 ignorato, solo con server finti. APERTO: lo sviluppatore non ha riferito l'esito dei singoli punti di T9, né dei sette rimasti da 2.1 e 2.2; prima del tag v1.3.0 servono quell'esito e un nuovo controllo dei segreti; dopo la pubblicazione verificare che GitHub riporti il digest dei file.

### 2.2: Ripresa affidabile: far partire subito il video, salvare il punto e verificare gli aggiornamenti (2026-12-30)

Fase 2.2 (Ripresa affidabile) chiusa su richiesta dello sviluppatore prima della sua prova: "chiudi la 2.2 e inizia a fare altro, ti dico dopo io". "Continua a guardare" parte direttamente, con schermata di avvio al posto dell'elenco delle versioni; il punto si salva sul PC ogni 5 secondi e sul server ogni 10, e si recupera dopo un crash; un aggiornamento si installa solo se il file coincide con quello pubblicato. cargo test: 312 passati, smoke test superato, solo con server finti. Exe di prova: target/trial/release/streamfast.exe (dice ancora 1.2.0). APERTO: i sette punti di prova in tasks/T6.md (3 della 2.2, 4 rimasti dalla 2.1) non sono ancora stati provati; lo sviluppatore riferirà dopo. L'aggiornamento vero si verifica con la prossima release.

### 2.1: Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, senza Live TV (2026-12-29)

Fase 2.1 (Cataloghi completi) chiusa su conferma dello sviluppatore. La Home mostra tutti i cataloghi tranne la Live TV e carica ogni riga quando sta per comparire, al massimo 4 richieste insieme; i poster si scaricano solo in vista (massimo 6 insieme, 400 in memoria); Film e Serie caricano i propri titoli scorrendo; la ricerca interroga tutti i cataloghi che la accettano; titoli simili dentro il riquadro e "Filtra versioni..." centrato. `cargo test`: 215 passati, smoke test superato. Exe di prova in target/trial/release (dice ancora 1.2.0), nessuna release in questa fase. Codice di opencode-go/deepseek.
Aperti: tutto provato solo con server finti; le quattro prove sull'istanza vera non sono state riferite (se compaiono "Film", "Serie TV" e "More Like This" non si sa). La ricerca mostra i risultati solo quando tutti i cataloghi hanno risposto; chiudendo l'app durante il caricamento i cataloghi appena arrivati non vengono salvati; le pagine Film e Serie copiano ancora l'intera lista dei titoli a ogni fotogramma.
