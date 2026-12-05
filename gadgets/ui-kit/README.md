# torchsnap-ui-kit

The part of gadget UI that the host and the gadgets share and that knows
nothing of GPUI. It builds natively for the host and for `wasm32-wasip2`
for the gadgets, and depends on no other `torchsnap-*` crate, which the
architecture test checks.

It holds the actions of a row or an entry (`Action`, `Actions`, `Slot`),
`Icon` and `Key`. `torchsnap-gadget-ui` re-exports them under the paths
gadgets already use.

[The gadget UI specification](../../docs/spec/gadget-ui.md) describes
what the crate is built into: the props of the layout primitives, the
`Ui` trait with its two backends, and the shared components.
