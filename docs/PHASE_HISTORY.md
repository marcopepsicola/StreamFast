# Phase history

Built by `tools/phaseend_index.py history` from the PhaseEnds and rebuilt at each close; never edited by hand. Each phase's PhaseEnd holds the rest.

## Phases

- 1.1 | 2026-12-29 | Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso | Fase 1.1 (Controllo di base) chiusa su conferma dello sviluppatore.
- 1.2 | 2026-12-29 | Ultima versione: ricordare la versione scelta per ogni film o episodio e riusarla | Fase 1.2 (Ultima versione) chiusa su conferma dello sviluppatore.
- 1.3 | 2026-12-29 | Pezzi scollegati: togliere ciò che non fa nulla e mostrare gli errori nascosti | Fase 1.3 (Pezzi scollegati) chiusa su conferma dello sviluppatore.
- 1.4 | 2026-12-29 | Prova reale: verificare l'app sull'istanza vera e preparare la versione 1.2.0 | Fase 1.4 (Prova reale), ultima della generazione 1, chiusa su conferma dello sviluppatore.
- 2.1 | 2026-12-29 | Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, senza Live TV | Fase 2.1 (Cataloghi completi) chiusa su conferma dello sviluppatore.

## This generation's recaps (2, newest first)

### 2.1: Cataloghi completi: mostrare in Home, Film e Serie tutti i cataloghi attivi, senza Live TV (2026-12-29)

Fase 2.1 (Cataloghi completi) chiusa su conferma dello sviluppatore. La Home mostra tutti i cataloghi tranne la Live TV e carica ogni riga quando sta per comparire, al massimo 4 richieste insieme; i poster si scaricano solo in vista (massimo 6 insieme, 400 in memoria); Film e Serie caricano i propri titoli scorrendo; la ricerca interroga tutti i cataloghi che la accettano; titoli simili dentro il riquadro e "Filtra versioni..." centrato. `cargo test`: 215 passati, smoke test superato. Exe di prova in target/trial/release (dice ancora 1.2.0), nessuna release in questa fase. Codice di opencode-go/deepseek.
Aperti: tutto provato solo con server finti; le quattro prove sull'istanza vera non sono state riferite (se compaiono "Film", "Serie TV" e "More Like This" non si sa). La ricerca mostra i risultati solo quando tutti i cataloghi hanno risposto; chiudendo l'app durante il caricamento i cataloghi appena arrivati non vengono salvati; le pagine Film e Serie copiano ancora l'intera lista dei titoli a ogni fotogramma.
