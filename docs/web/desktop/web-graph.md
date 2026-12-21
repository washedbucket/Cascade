# web/desktop/web-graph.js

The Code graph page of the browser build. It answers `graph_status`, `graph_find`, `graph_grep`, `graph_trace`, `graph_impact`, `graph_map` and `graph_clear` over the folder chosen with the Git or Code graph page. Nothing leaves the browser.

`graph_status` reads every code file under 1 MB (at most 20000), keeps unchanged ones from the last run by size and modification time, finds functions and types with one regular expression per language family, and links a call to the function of that name in the same file, or to the only one with that name. It is an approximation of the desktop graph, which parses with tree-sitter: calls through an ambiguous name are not linked.

`graph_find` ranks symbols by the words of the question. `graph_impact` walks callers, three levels, from the files Git reports as changed. `graph_map` lists the most called symbols per file within the token budget.
