# Team arena

A plugin page under **Plugins → Team arena** that automates Arena of Talents queueing in pure Rust + React without C++ or layout changes.

## How it works

1. Optionally enters the Individual Arena lobby (`map 2006`) via Time Circle (`n_run 18` → `n_run 17 0 1 <selfId>` → `#arena^0^1` on `qnai`).
2. Walks to **Tei Ken** (`vnum 2108`) and registers (`npc_req 2 <npcId>` → `n_run 135 0 2 <npcId>`).
3. Tracks queue confirmation (`sayi ... 2071`) and remaining daily entries (`sayi ... 2073`), waits through each match (`map 2015`), and re-registers until the target match count (default `5`) or `0` remaining entries is reached.