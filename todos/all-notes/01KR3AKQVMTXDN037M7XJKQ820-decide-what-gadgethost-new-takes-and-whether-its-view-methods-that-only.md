---
title: "Decide what GadgetHost::new takes and whether its view methods that only forward stay"
kind: refactor
component: gadget-host
status: needs-discussion
---
# Decide what GadgetHost::new takes and whether its view methods that only forward stay

The code of `torchsnap-gadget-host` is split into one file per subject, with `GadgetHost` as one type. A few changes of code that were noted for that split are open, as the split only moved code. Read in the code on 2027-01-01.

## Proposal

- `GadgetHost::new` takes the store, the frecency store and the services (ADR 207). The app then calls `set_console` (`gadget_host.rs`) and hands a `ProvisioningContext` to every `register_with_caps`. `new(ctx, console)` would replace all three.
- Most public view methods of `GadgetHost` (`views.rs`) are `self.sessions_of(gadget)?.<call>(..)` with a doc comment that repeats the one on `ViewSessions`, such as `send_view` or `close_view`. Only `open_view` (checks that the gadget runs and has the view) and `activate_view` (records frecency) add something. The host could offer `view_sessions(gadget)` and keep those two. Before handing out the sessions, check that a caller holding them across a turn-off and turn-on of the gadget does no harm: today every call looks the gadget up again.
- The functions in `lifecycle/start_stop.rs` take several loose references that all come from one slot, such as `apply_enabled_setting`. They could take the `GadgetSlot`.
- `ProvisioningContext` (`capabilities.rs`) implements `Clone` by hand and could derive it.
