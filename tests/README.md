# Tests

Shared test assets for the workspace. Per-crate unit and integration tests
live next to their code (`src/`, `tests/` inside each crate); this directory
holds cross-crate assets.

- `fixtures/` — provider record/replay data and sample directory trees.
- `fault/` — fault-injection scenarios and crash-point harness inputs
  (technical design §14.3).

See `docs/TECHNICAL_DESIGN.md` §14 for the full strategy.
