# Gadget UI: plan

The order in which [the gadget UI specification](gadget-ui.md) is built.
This is the loose plan: the three phases and their order are fixed, the
steps inside a phase are a first cut.

## Phase 1: the new layer beside the old kinds

1. Count the code with one method (non-blank, non-test lines): the
   gadget-ui crates, the launcher's gadget view and the parts of
   `torchsnap-ui` the primitives replace.
2. Measure a long text in one GPUI text element, for the code component.
3. The GPUI-free crate: the props types, the `Primitive` trait, the `Ui`
   trait.
4. The GPUI backend in `torchsnap-ui`, with the text steps on the new
   scale.
5. Decoding and checking of the new primitives, and the bridge.
6. The tab stops and the keyboard in the launcher.
7. The shared components.

## Phase 2: switching over, one at a time

1. The host's own UI: the result list, the inline frame, the
   confirmation of destructive actions.
2. The clipboard.
3. The bundled gadgets: calculator, emoji picker, hello world, bangs,
   open URL, awake, ZeroTier, and the gadget template.

## Phase 3: the old kinds go

1. Remove the node kinds of API 0.11 and their validator rules.
2. Gadget API 0.12: both WIT packages, the SDK, the manifest `api`, the
   released-API check and `accepted-breaks.toml`, the generated
   vocabulary.
3. The gadget architecture docs and the gadget development guide.
4. Count the code again with the method of step 1.1 and report.
