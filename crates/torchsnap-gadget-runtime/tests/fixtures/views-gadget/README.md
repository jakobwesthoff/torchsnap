# views-gadget

Test fixture built on the gadget SDK, with views that each exercise one
path of the host's view sessions:

- `list` (prefix `v `): a list of the notes the gadget holds, filtered
  by the query. Each row has two actions. The primary one, `Run`, adds a
  row `ran <note>` to the list, so a test sees in the next tree that the
  action arrived. The one in the copy slot dismisses the launcher. The
  action `"Panic"` panics in the view's update, which traps the call.
  `"Spin"` loops in it until the host cuts the call, and after
  `"StickOnClose"` the view's `close` loops until the host cuts it.
- `plain`: a view without a prefix, reachable by action only.

The gadget answers the search prefix `vs ` with no rows, so a test can
tell a query routed to a view from one routed to `search`.
