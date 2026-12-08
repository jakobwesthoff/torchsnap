# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Sample memory footprint of Torchsnap and its WebKit processes
memsnap *ARGS:
    tools/memsnap {{ARGS}}

# Run a full memory benchmark (build → launch → measure → report)
bench-memory description *ARGS:
    tools/bench-memory -d "{{description}}" {{ARGS}}

# Format a memsnap JSON file into an ASCII summary table
memsnap-report *ARGS:
    tools/memsnap-report {{ARGS}}

# Measure show and query latency through the control channel
bench-speed *ARGS:
    tools/bench-speed {{ARGS}}

# Measure the steps of a keystroke in a gadget view through `view.trace`
bench-view *ARGS:
    tools/bench-view {{ARGS}}
