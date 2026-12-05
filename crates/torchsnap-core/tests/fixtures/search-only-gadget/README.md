# Search-only Test Gadget Fixture

Exports `lifecycle` and `search`. Tests use it to prove the host calls a present optional export and treats the absent ones (`shortcuts`, `setting-events`, `messaging`, `tasks`) as no-ops or typed errors.

Build with `just build-test-fixtures`; the committed `.wasm` next to this file
is the artifact the tests load.
