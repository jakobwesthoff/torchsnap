# Under-bundled Test Gadget Fixture

Exports `lifecycle`, `gadget-events` and `search`, and describes the prefix `=x`, which starts with the calculator's
bundled prefix `=`. The loader tests install it in the user's gadget directory to prove that the host refuses to
enable it.

Build with `just build-test-fixtures`; the committed `.wasm` next to this file
is the artifact the tests load.
