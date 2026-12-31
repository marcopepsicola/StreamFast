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

- <note, correction, priority change, or question>
- R91 Resto della velocità (tempi visibili, riapertura sull'ultima schermata, video preparato, 60 fps provati sul PC dello sviluppatore, precaricamento già attivo in AIOStreams): fase velocità dopo la 2.5 -> Gen 3
- R92 Cataloghi generati dall'app da TMDB, righe "Perché hai visto" e "Potrebbero piacerti", ricerca TMDB in parallelo con filtri propri accesi di partenza -> Gen 3
- R93 Prima di pianificare R92: provare se un titolo TMDB fuori dai cataloghi dell'istanza si riproduce, e quanta cronologia restituisce l'istanza -> Gen 3
- R95 Open source: GPL-3.0 (licenza libmpv da verificare), licenza Inter, README pubblico, repository nuovo e pulito con il collegamento aggiornamenti spostato con cura; dopo la 2.8, non deciso, da riproporre -> Gen 3
- R98 Esperimento "video di una versione, audio di un'altra" con spostamento manuale, se gli interessa -> Gen 3
- R100 Sottotitoli cercati dall'app senza chiavi (addon OpenSubtitles di Stremio, uso da verificare), lingua, ritardo manuale, poi sincronizzazione automatica -> Gen 3
