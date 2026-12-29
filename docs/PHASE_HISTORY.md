# Phase history

Built by `tools/phaseend_index.py history` from the PhaseEnds and rebuilt at each close; never edited by hand. Each phase's PhaseEnd holds the rest.

## Phases

- 1.1 | 2026-12-29 | Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso | Fase 1.1 (Controllo di base) chiusa su conferma dello sviluppatore.

## This generation's recaps (1, newest first)

### 1.1: Controllo di base: un solo comando prova tutta l'app su questo PC, player compreso (2026-12-29)

Fase 1.1 (Controllo di base) chiusa su conferma dello sviluppatore. `cargo test`: 50 passati su Windows, compresi gli 8 del player, che ora falliscono (non saltano) se mancano libmpv o ffmpeg; in CI `STREAMFAST_ALLOW_MISSING_FFMPEG=1` dichiara l'assenza di ffmpeg (effetto visibile solo dopo il push). Scheda progetto senza TODO, README corretto (nomi pacchetti Linux/macOS non provati). Il codice è stato scritto da opencode-go/deepseek, al primo tentativo. Aperto: 2 avvisi in src/ui.rs (righe 2020, 2129) diventeranno errori in una futura Rust, proposta: correggerli in 1.3; `cargo` non nel PATH di Windows; l'avvio normale dell'app cancella le DLL libmpv di altre versioni e streamfast-prev.old.
