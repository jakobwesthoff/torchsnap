---
title: "Decide which controls let Enter and Space reach their parents"
kind: investigation
component: ui
status: needs-discussion
horizon: someday
origin: review
tags: [gpui-rewrite, ux, accessibility]
---
# Decide which controls let Enter and Space reach their parents

In torchsnap-ui, Button, Switch, FilterPill and SegmentedControl let
Enter and Space key-downs reach their parents; only banner, sidebar and
disclosure stop them (`stop_activation_keys` in
`crates/torchsnap-ui/src/controls/interaction.rs`, since the ui middle
layer, 2026-11-25). It has always been so. Making every control stop
them would keep a parent's Enter action, such as a dialog's default
button, from running while another control has focus.

Jakob kept the behaviour on 2026-11-25 but is unsure which behaviour is
right (asqr 01M88ZFENNXC4FTJ1MHG5MH9XY): look at what macOS and the
platform guidelines expect per control kind, validate it against the
windows that use these controls, and decide.

## Revisit when

No trigger known; reconsider at the next sweep.
