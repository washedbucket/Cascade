# Cascade Bug Audit v1.6

Fixed during the v1.6 audit:

- Prefill requests could remain in prefill phase after their prompt completed.
- A request could be scheduled twice in one engine step.
- Equal-priority phase ordering could put prefill ahead of decode.
- Equal-priority arrival ordering favored newer requests.
- Zero-token generation requests could emit one token.
- Paged KV append could partially mutate a sequence before returning allocation failure.
- Domain matching could panic on non-ASCII byte boundaries.
- API and model downloads could use separate HTTP connection pools.
- Network policy checks could be bypassed by unmanaged model download paths.
- Model redirects could move to a host outside the configured policy.
- Resumable downloads could append a mismatched or malformed partial range.
- Model filenames could contain path traversal components.
- Long-running LRU heaps could grow from stale entries without compaction.
- Sandbox fallback exposed the host home directory read-only.
- Unused runtime dependencies and stale imports increased the build surface.

Validation limits:

The current development environment does not provide `rustc` or `cargo`, so a native compilation result is not claimed for this environment. Source-level, manifest, dependency, security-pattern, and structural checks were performed.
