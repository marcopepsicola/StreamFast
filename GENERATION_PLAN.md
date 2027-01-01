# Generation 2 — Una StreamFast più bella e completa

Goal: StreamFast mostra tutto il catalogo dell'utente con loghi e immagini giuste, riparte subito da dove eri, ha un solo stile moderno in ogni schermata e parla più lingue.
Done-criteria: la Home mostra tutti i cataloghi tranne la Live TV; Continua a guardare parte senza passaggi intermedi e un crash non fa perdere il punto; banner e scheda mostrano il logo del titolo; nessuna schermata ha ancora la grafica vecchia; i badge delle versioni sono quelli dello sviluppatore e si scelgono dalle impostazioni; l'app si usa in almeno sei lingue; una nuova versione provata sull'istanza reale è pronta da pubblicare.

## Phases

- 2.1 Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, Live TV esclusa | milestone: scorrendo la Home compaiono tutti i cataloghi attivi in AIOStreams, senza Live TV, e l'app resta fluida mentre si caricano | scope: (I3) togliere il limite di 6 in `src/ui.rs:801` e quello della ricerca in `src/aiostreams.rs:597`; ogni riga si carica quando sta per comparire, con un tetto alle richieste contemporanee (oggi una per catalogo, senza tetto), e un errore resta nella sua riga; riconoscere la Live TV (`livetv`), che oggi il client scambia per film, e saltare i cataloghi che si aprono solo con un genere (`genreRequired`); le pagine Film e Serie, che oggi riusano solo le righe della Home, devono arrivare a tutti i cataloghi; server finto con circa 36 cataloghi di tipo diverso. Due ritocchi piccoli: (I4) i titoli simili non escono più dal riquadro della scheda; (I16) testo "Filtra versioni..." centrato in altezza. Da provare sull'istanza reale: se "Film", "Serie TV" e "More Like This", senza icona Home nel pannello, arrivano con `genreRequired`. Ricerca: R0-001, R0-004 | depends: — | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.1.md
- 2.2 Ripresa affidabile: far partire subito il video, salvare il punto e verificare gli aggiornamenti | milestone: un clic in Continua a guardare porta dritto al video senza mostrare l'elenco delle versioni; se chiudo l'app a forza, alla riapertura il titolo riparte al massimo pochi secondi prima | scope: (I6) schermata di avvio del player al posto dell'elenco mentre si cercano le versioni, con un modo per annullare; l'elenco si apre solo se la versione ricordata non c'è più o la ricerca fallisce. Oggi l'avvio dipende dal fatto che la finestra delle versioni sia aperta, quindi non basta nasconderla. (I19) posizione salvata a intervalli sul disco, per profilo e senza indirizzi, e inviata al server durante la visione, non solo alla chiusura; mai chiamate sincrone a mpv. Aggiornamento automatico: confrontare il file scaricato con l'impronta SHA-256 che GitHub pubblica per ogni file di release, e non installare se non coincide. Ricerca: R0-001, R0-002, R0-004 | depends: 2.1 | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.2.md
- 2.3 Loghi e immagini: mostrare il logo del titolo e le immagini orizzontali giuste, presto | milestone: banner e scheda mostrano il logo del titolo non deformato, Continua a guardare mostra l'immagine dell'episodio o quella orizzontale del film, e se manca la chiave TMDB l'app lo dice | scope: (I5, I10) leggere `Logo`, `Thumb` e le immagini della serie che l'istanza manda già negli elenchi, senza richieste in più; logo in proporzione dentro uno spazio massimo, testo del titolo se il logo manca; (I7) immagine propria dell'episodio, sfondo orizzontale per i film, poster ritagliato mai. TMDB solo per ciò che l'istanza non manda, con la chiave di chi usa l'istanza: `fetch_tmdb_credentials` oggi la cerca nel posto sbagliato della risposta (va letta in `data.userData`) e mette l'indirizzo dell'istanza nell'errore. Chiave mai salvata su disco né nei log; avviso discreto con spiegazione se manca; citazione di TMDB nelle Informazioni, come chiede TMDB. Precedenza alle immagini visibili, tetto unico ai download, cache su disco; tempi misurati prima e dopo. Server finto con rotte Jellyfin, loghi e episodi. Ricerca: R0-001, R0-002, R0-004, R0-005 | depends: 2.1 | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.3.md
- 2.4 Stile e Home: creare lo stile comune, i pulsanti disegnati e la nuova Home | milestone: la Home ha il nuovo aspetto scelto dallo sviluppatore, con pulsanti disegnati e angoli leggermente smussati su poster e banner | scope: (I12) prima una proposta visiva della Home in due o tre varianti, in immagini, che lo sviluppatore sceglie: nessun test può giudicare l'estetica; poi colori, spazi, testi e angoli in un solo posto, in file nuovi fuori da `src/ui.rs`, con componenti riusabili (pulsante, icona, scheda, riga, finestra, campo, avviso); (I8) icone disegnate come forme, come già fa il player, al posto di X, < e >; (I11) angoli smussati di poco, immagini comprese; Home, banner e barra in alto rifatti con questi componenti. Ricerca: R0-003, R0-004 | depends: 2.3 | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.4.md
- 2.5 Stile ovunque: portare ogni altra schermata allo stile nuovo, impostazioni a tutta finestra comprese | milestone: girando per tutta l'app non si trova più nessuna schermata, finestra o pulsante con la grafica vecchia, e le impostazioni usano tutta la finestra senza tagliare l'elenco | scope: (I12, I8) scheda, versioni, catalogo aperto, Film, Serie, ricerca, accesso, profili, comandi del player, avvisi, aggiornamento; (I9) impostazioni a tutta finestra con la barra laterale di oggi, elenchi lunghi che scorrono. Un controllo cerca colori, angoli e pulsanti scritti fuori dai componenti comuni; elenco delle schermate con immagine prima e dopo. I comandi del player cambiano solo d'aspetto. Ricerca: R0-003 | depends: 2.4 | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.5.md
- 2.6 Badge delle versioni: usare i badge dello sviluppatore, tutte le lingue e la scelta di quali vedere | milestone: l'elenco delle versioni mostra i badge nello stile del gist dello sviluppatore, senza scaricare nulla, e una sezione delle impostazioni decide quali vedere | scope: (I13) i 40 badge del gist ridisegnati dentro l'app come forme e testo (il gist usa SVG, che l'app non legge; `library.svg` lì manca); lingue: dalle 25 che l'app riconosce alle 53 voci dell'elenco di AIOStreams, stesso stile; resta la differenza tra dato certo e dato dedotto dal titolo, col "?" come fa il gist; (I15) sezione nelle impostazioni per gruppi (lingue, sottotitoli, risoluzione, sorgente, HDR, audio, canali, codec, dimensione, servizio), con anteprima e una scelta iniziale più asciutta di oggi; i badge nascosti restano validi per il filtro. Nessun logo ufficiale Dolby, DTS o IMAX: solo testo disegnato da noi. Ricerca: R0-003, R0-006 | depends: 2.5 | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.6.md
- 2.7 Etichette sui poster: mostrare una breve etichetta sui poster, disattivabile dalle impostazioni | milestone: i poster mostrano al massimo un'etichetta ("Nuova uscita", "Nuovi episodi", "Dal regista X", "Con X") e una casella nelle impostazioni la spegne | scope: decisione R5 della generazione 1; torna la casella "Etichette sui poster", oggi nascosta, nella sezione creata in 2.6; dati dall'istanza quando bastano (persone, date), TMDB per il resto, solo per i poster visibili e tenuti in cache; senza chiave TMDB le etichette che ne hanno bisogno non compaiono; regole scritte per ogni etichetta, una sola per poster. Ricerca: R0-001, R0-002, R0-005 | depends: 2.3, 2.6 | status: closed | phase-end: phase-ends/PhaseEnd_Phase2.7.md
- 2.8 Lingue dell'app: tradurre tutti i testi e aggiungere la scelta della lingua nelle impostazioni | milestone: cambio lingua nelle impostazioni e tutta l'app, errori compresi, passa subito a quella lingua senza riavvio | scope: (I14) testi raccolti in un solo posto, senza librerie nuove; italiano, inglese, spagnolo, francese, tedesco e portoghese, che i caratteri già inclusi coprono; plurali e frasi con valori; al primo avvio la lingua del sistema, italiano per chi usa già l'app; un test fallisce se a una lingua manca un testo. Le parole italiane che il codice cerca nei titoli delle versioni non si traducono. Nomi dei cataloghi e trame restano nella lingua che manda l'istanza. Aggiornare la convenzione "testi in italiano" in `HOW_WE_WORK.md`. Ricerca: R0-003 | depends: 2.7 | status: open | phase-end: phase-ends/PhaseEnd_Phase2.8.md
- 2.9 Prova reale: verificare tutto sull'istanza vera, anche senza rete, e preparare la versione | milestone: lo sviluppatore completa una breve lista di prove sulla propria istanza, compresa quella con la rete staccata, e la nuova versione è pronta per il suo push | scope: (I17) rete staccata: errori in rosso e avviso sui preferiti; una prova per ogni richiesta I3-I16 e I19; chiusura forzata durante un film; finestra piccola e grande; correzione dei difetti trovati, nessuna funzione nuova; `README.md`, numero di versione nei quattro punti, note di rilascio, commit e tag locale. Ricerca: R0-002 | depends: 2.8 | status: open | phase-end: phase-ends/PhaseEnd_Phase2.9.md

## Ordering rationale

- 2.1 è prima perché l'ha chiesto lo sviluppatore. Porta anche il tetto alle richieste, che serve alle immagini di 2.3.
- 2.2 e 2.3 vengono prima della grafica: cambiano che cosa c'è sullo schermo (avvio del player, loghi, immagini orizzontali), e la nuova Home va disegnata con i contenuti veri.
- 2.4 e 2.5 sono separate perché lo stile si sceglie una volta sulla Home e poi si applica. Tra le due non si pubblica: lo sviluppatore non vuole vecchio e nuovo insieme.
- 2.6 e 2.7 usano i componenti nuovi. Le etichette sono un'aggiunta che si può spegnere, quindi vengono dopo la scelta dei badge.
- 2.8 arriva quando i testi sono definitivi, per non tradurli due volte. 2.9 è una fase a sé perché il server finto non sostituisce l'istanza reale.

## Standing constraints

- L1: le correzioni a player, aggiornamento e finestre già decise restano (elenco in `docs/PRE_PA3_STATE.md`, "Decided, not to be undone"). Lo stile nuovo cambia l'aspetto, non quei meccanismi.
- L2: password, token e chiavi, compresa quella TMDB, mai in log, errori, cache, test o commit. Indirizzo dell'istanza mai in errori, test o commit.
- Test e agenti non usano mai l'istanza reale. Server finto e dati finti non provano nulla su un server vero: ogni fase dice che cosa resta da provare lì.
- Il codice dei task lo scrive sempre opencode-go/deepseek (R1). Le scelte di aspetto le fa l'esperto nel brief, su una variante già approvata.
- Nessuna libreria nuova. Unica eccezione prevista: `sha2` per 2.2, già scaricata oggi come dipendenza indiretta.
- `src/ui.rs` (11.788 righe) non si riordina tutto insieme: il codice nuovo va in file nuovi, e una schermata esce dal file solo quando la fase la rifà.
- I `config.json` esistenti devono continuare a caricarsi; ogni opzione nuova ha un valore iniziale.
- Niente attese sul thread dell'interfaccia. L'app deve restare fluida con 36 cataloghi.
- Windows è la piattaforma provata a mano; Linux e macOS solo dalla CI. Solo lo sviluppatore fa push.

## Developer decides

- Etichette sui poster (2.7): erano promesse per questa generazione (R5), ma ora i badge sembrano troppi. Consiglio: tenerle, al massimo una per poster e disattivabili; se non interessano più si toglie la 2.7 senza toccare il resto.
- Verifica degli aggiornamenti (in 2.2): consiglio di includerla. È un lavoro piccolo, GitHub pubblica già l'impronta di ogni file, e oggi l'app controlla solo che il file non sia vuoto.
- Versione intermedia: consiglio di prepararne una dopo la 2.3, con cataloghi, ripresa e loghi, senza aspettare la grafica nuova. La versione completa esce dopo la 2.9.
- Lingue (2.8): consiglio le sei elencate. Cinese, giapponese, coreano e arabo richiedono altri caratteri nel file dell'app, e l'arabo anche la scrittura da destra a sinistra.

## Out of this generation

- I18, audio in ritardo al primo avvio di un episodio: generazione 3, solo se si ripresenta.
- Live TV: esclusa per scelta dello sviluppatore.
- Password dell'istanza in chiaro in `config.json`: richiede una soluzione diversa per ogni sistema operativo; rischio noto e accettato per ora (L2).

## Research

In `phase-ends/current/research/`, dal 2026-12-29 (la generazione 1 ha rapporti con gli stessi numeri in `phase-ends/phase-1.1/research/`: non sono questi).

- R0-001: AIOStreams letto nel suo codice: loghi, immagini degli episodi, cataloghi, Live TV, chiave TMDB.
- R0-002: il nostro client: richieste, immagini lette, TMDB, posizione di visione, aggiornamento, server finto.
- R0-003: interfaccia: stile, pulsanti con caratteri, impostazioni, badge, testi italiani, configurazione.
- R0-004: Home, banner, scheda, Continua a guardare, caricamento immagini, salvataggio del punto.
- R0-005: TMDB: loghi, immagini, limiti, citazione richiesta. Parziale: la parte su AIOStreams è in R0-001.
- R0-006: il gist dei badge: 40 voci, formati, lingue mancanti, marchi.

Non ancora coperto: se i metadati dell'istanza dello sviluppatore contengono il logo e l'immagine orizzontale per tutti i titoli. Si vede solo lì, alla prova della 2.3; per i titoli scoperti c'è TMDB.

## Changes
- 2026-12-29 router: phase 2.1 status -> closed
- 2026-12-30 router: phase 2.2 status -> closed
- 2026-12-30 router: phase 2.3 status -> closed
- 2026-12-30 router: phase 2.4 status -> closed
- 2026-12-31 router: phase 2.5 status -> closed
- 2026-12-31 router: phase 2.6 status -> closed
- 2027-01-01 router: phase 2.7 status -> closed
