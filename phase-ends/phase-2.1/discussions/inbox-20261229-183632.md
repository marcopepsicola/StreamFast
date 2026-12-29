# INBOX

<!-- The developer writes here whenever they want; nobody asks them to. Freeform bullets.
     The loop consumes it at every task boundary (the mod), with `tools/status.py inbox-consume`,
     which prints the contents, archives them to discussions/inbox-<ts>.md and empties
     this file. Items that change the plan become plan_edit.py edits with a Changes line;
     items that change a standing fact go to HOW_WE_WORK.md.
     Routing: each bullet becomes an I<n> row in discussions/INDEX.md, deferred:<P> or now.
     First match wins: `-> 3.12` / `-> Gen 4`; `Gen N` beyond this generation; a later
     plan phase id (`3.11 ...`); the word `later` (next open phase); else now. The current
     or an earlier phase, or an id not in GENERATION_PLAN.md, routes now. -->

- Richiesta dello sviluppatore 1 (da fare per prima): la Home mostra solo i primi 6 cataloghi (fino ad "Azione e Adrenalina"); deve mostrare tutti quelli attivi in AIOStreams, Live TV esclusa per ora. Causa: `.take(6)` in src/ui.rs:801 (anche la ricerca Stremio, src/aiostreams.rs:597). Attenzione: circa 36 cataloghi, non caricarli tutti insieme; "Film", "Serie TV", "More Like This" non hanno l'icona Home in AIOStreams (docs/feedback-gen2/cataloghi-1.png, cataloghi-2.png) -> Gen 2
- Richiesta 2: i "titoli simili" nella scheda escono leggermente dal riquadro (docs/feedback-gen2/scheda-film.webp) -> Gen 2
- Richiesta 3: logo del titolo al posto del testo nella scheda, senza stretcharlo; metadati (loghi, copertine, poster) presi il più velocemente possibile dalla sua istanza AIOStreams, con la chiave TMDB di chi usa l'istanza; se manca va segnalato -> Gen 2
- Richiesta 4: cliccando un titolo in "Continua a guardare" non deve apparire nemmeno per un attimo la pagina di ricerca dei flussi -> Gen 2
- Richiesta 5: in "Continua a guardare" (landscape) gli episodi mostrano l'immagine dell'episodio, i film l'immagine landscape e non il poster tagliato -> Gen 2
- Richiesta 6: pulsanti veri disegnati al posto di quelli con caratteri da tastiera (x, <, >), ovunque (docs/feedback-gen2/pulsante-x.png, pulsanti-frecce.png) -> Gen 2
- Richiesta 7: impostazioni che usano tutta la finestra, o una bella tendina; oggi l'elenco si taglia (docs/feedback-gen2/impostazioni.png) -> Gen 2
- Richiesta 8: logo del titolo anche nell'hero banner -> Gen 2
- Richiesta 9: angoli di poster e hero banner un po' smussati, non troppo -> Gen 2
- Richiesta 10: Home più bella, moderna, cozy, minimal, semplice e funzionale; la stessa grafica in tutte le sezioni, nessuna parte rimasta vecchia -> Gen 2
- Richiesta 11: badge delle versioni come https://gist.github.com/marcopepsicola/18a6d717b348faebd9ffa0643e50d5ed (suoi, fatti per AIOStreams), copiati dentro l'app senza caricarli da fuori, aggiungendo le lingue mancanti -> Gen 2
- Richiesta 12: app tradotta in più lingue, con scelta della lingua nelle impostazioni -> Gen 2
- Richiesta 13: troppi badge su film e serie; una sezione nelle impostazioni per scegliere quali vedere (docs/feedback-gen2/versioni-badge.png) -> Gen 2
- Richiesta 14: centrare la scritta "Filtra versioni..." -> Gen 2
- Rimasto da Gen 1: prova 7 (rete staccata: errori in rosso, avviso sui preferiti) mai fatta -> Gen 2
- Rimasto da Gen 1: audio in ritardo al primo avvio di un episodio, causa non indagata; solo se lo sviluppatore lo rivede -> Gen 2
- Rimasto da Gen 1: un crash o la chiusura forzata perdono ancora il punto di visione -> Gen 2
