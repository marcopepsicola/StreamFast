# GenerationEnd — Generation 1: Completare la 1.1.7
Closed: 2026-12-29 | Phases: 4 (4 closed)

## Phases
- 1.1 | Controllo di base: rendere affidabili i test in locale e completare la scheda del progetto | milestone: un solo comando esegue tutti i test su questo PC, compresi gli 8 del player con libmpv e ffmpeg veri, e se manca uno dei due lo segnala invece di risultare verde | closed | phase-ends/PhaseEnd_Phase1.1.md
- 1.2 | Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla | milestone: scelgo una versione, chiudo e riapro l'app, e lo stesso film o episodio riparte con quella versione; se non esiste più, si apre l'elenco delle versioni | closed | phase-ends/PhaseEnd_Phase1.2.md
- 1.3 | Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti | milestone: ogni opzione nelle Impostazioni ha un effetto visibile e, se il server non risponde, cataloghi, stagioni, episodi e versioni mostrano un messaggio in italiano invece di una lista vuota | closed | phase-ends/PhaseEnd_Phase1.3.md
- 1.4 | Prova reale: verificare l'app sull'istanza vera e preparare la nuova versione | milestone: lo sviluppatore completa una breve lista di prove sulla propria istanza (accesso, profilo, catalogo, riproduzione, ripresa dell'ultima versione, un errore di rete) e la nuova versione è pronta per il suo push | closed | phase-ends/PhaseEnd_Phase1.4.md

## Decisions that still bind
-

## Deferred
- from T5: niente (unconsumed)
- from T6: nothing; last task of the phase (unconsumed)
- I1 (deferred:1.4): 2026-12-29 (developer, at phase 1.4): add %USERPROFILE%\.cargo\bin to the user Path so `cargo test` works in a new termi
- I2 (deferred:1.3): 2026-12-29 (per 1.3, da T3): episodio, riaprendo l'elenco durante la riproduzione e cambiando versione, la posizione va
- from T8: nothing (unconsumed)
- from T5: T6 must check on the real server that the id in Items/Resume matches the one sent, movie and episode; ask the developer not to press Disconnetti before the reopening check, and whether they pressed it before the first trial (unconsumed)

## Plain-English Recap
{{AUTHORED:recap}}
