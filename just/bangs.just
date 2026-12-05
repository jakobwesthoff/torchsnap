# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Download the DuckDuckGo bang database into the bangs
# gadget's bundled assets directory. The WASM guest reads the
# file via the `assets::read` host import as a fallback when
# the gadget cannot fetch a fresh copy from DDG at runtime.
# The file ships inside the `.torchsnap` archive produced by
# `just build-gadget bangs`.

# The URL is overridable so the recipe tests can serve a response
# without the network.
bang_url := env("TORCHSNAP_BANG_URL", "https://duckduckgo.com/bang.js")

# The download lands in a temporary file next to its destination and
# replaces it only when it is a list of bangs with the fields the gadget
# deserializes (`BangEntry`), so an error page or a captive portal cannot
# overwrite a good fallback. The file sits in the gadget directory, which
# `package-gadget` packs without a whitelist, so the trap removes it.

# Download DuckDuckGo bang database into gadgets/bangs/assets/
asset-bang-data:
    #!/usr/bin/env bash
    set -euo pipefail
    dst="gadgets/bangs/assets/bang.json"
    mkdir -p "$(dirname "$dst")"
    tmp=$(mktemp "$dst.XXXXXX")
    trap 'rm -f "$tmp"' EXIT
    echo "Downloading DuckDuckGo bang database..."
    curl -fsSL '{{ bang_url }}' -o "$tmp"
    if ! jq -e 'type == "array" and length > 0 and all(.[]; type == "object" and (.t | type == "string") and (.s | type == "string") and (.u | type == "string") and (.d | type == "string"))' "$tmp" >/dev/null; then
        echo "Error: the download is not a list of bangs; $dst is unchanged." >&2
        exit 1
    fi
    mv "$tmp" "$dst"
    echo "Bang data: done ($(jq length "$dst") bangs)."

# `build-gadget bangs` calls this, so a release never packs the gadget
# without its fallback. An existing file is kept, also an old one:
# `just asset-bang-data` refreshes it.

# Download the bang database unless gadgets/bangs/assets/bang.json exists
ensure-bang-data:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -s gadgets/bangs/assets/bang.json ]; then
        echo "Bang data: present."
    else
        "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . asset-bang-data
    fi
