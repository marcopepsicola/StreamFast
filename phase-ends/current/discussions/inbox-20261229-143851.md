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
- 2026-12-29 (developer, at phase 1.4): add %USERPROFILE%\.cargo\bin to the user Path so `cargo test` works in a new terminal.
- 2026-12-29 (per 1.3, da T3): episodio, riaprendo l'elenco durante la riproduzione e cambiando versione, la posizione va alla serie invece che all'episodio (usare versions_item_id in open_and_play); "Aggiorna" nell'elenco carica la serie e rilegge la cache (src/ui.rs load_streams). Anche i 2 avvisi src/ui.rs:2020,:2129.
