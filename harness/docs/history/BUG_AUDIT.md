# Bug and Performance Audit

## Fixed during rewrite

The rewrite removed the old Python hot-path dependency, consolidated manifest planning, bounded KV growth, made cache limits byte-aware, kept priority ordering deterministic, removed shell interpreter execution from the direct executor, rejected shell control operators, made sandbox failure closed, re-checked redirected network destinations, and stopped treating non-native sandbox platforms as safely isolated.

## Current environment limitation

The current environment has no Rust toolchain available. Package installation attempts were network-limited, so native compilation could not be executed here.

## Validation performed

Rust source files contain no `//`, `/*` or `*/` comments. YAML files contain no source comments. The project structure, imports and configuration files were reviewed statically. Python-side legacy tests were intentionally not used as proof of Rust correctness.


## v1.4 findings and fixes

The configuration layer now persists per-mode instruction overrides with a defaulted field so older config files remain readable. The settings screen previously treated its sixth item through a modulo-six mapping, which made the new mode instruction item route to the tools screen; the index handling now matches the rendered list. Managed generic network requests previously created a new HTTP client for every fetch and followed redirects before the final policy check; the client is now process-shared and redirects are disabled. Provider clients already used a shared instance and now use the same bounded connection-pool strategy.
