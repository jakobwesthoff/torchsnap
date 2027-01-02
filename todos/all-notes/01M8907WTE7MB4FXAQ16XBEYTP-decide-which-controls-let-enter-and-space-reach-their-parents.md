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
`crates/torchsnap-ui/src/controls/interaction.rs`, since
2026-11-25). It has always been so. Making every control stop
them would keep a parent's Enter action, such as a dialog's default
button, from running while another control has focus.

Decided on 2026-11-25: the behaviour is kept for now. Open: which behaviour
is right. Look at what macOS and the
platform guidelines expect per control kind, validate it against the
windows that use these controls, and decide.

## Revisit when

No trigger known; reconsider at the next sweep.
