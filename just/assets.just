# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file generates all visual and binary assets from their source
# files. It covers the document icon, tray icon alpha-mask creation,
# the app icon candidates and the timezone data. The app bundle takes
# the compiled app icon from `assets/app-icon/compiled/` as it is.
# The recipes are incremental, they skip outputs that are already up
# to date relative to their sources, except `asset-bang-data`, which
# downloads on every run.
#
# The mascot images and their data in assets/mascot/ (`mascots.json`,
# `mascot-groups.json`) are drawn and exported outside this repository and
# are tracked as the export writes them.
# `timezone-coordinates.json` in the same folder is not exported: the
# `asset-timezone-data` recipe generates it locally from `zone.tab`.

# Generate all assets (timezone data, tray icon, bang data)
assets: asset-timezone-data asset-tray-icon asset-bang-data

# The document icon Finder shows for `.torchsnap` files: a white page
# with a folded corner carrying the app icon. `iconutil` only exists on
# macOS, which is also the only platform that uses the `.icns`.

# Generate the `.torchsnap` document icon from the compiled app icon (macOS, incremental)
[macos]
asset-document-icon:
    #!/usr/bin/env bash
    set -euo pipefail
    source_icon="assets/app-icon/compiled/app-icon-1024.png"
    icns="assets/document-icon/gadget-document.icns"
    if [ -f "$icns" ] && [ "$icns" -nt "$source_icon" ]; then
        echo "Document icon: up to date."
        exit 0
    fi

    echo "Generating document icon..."
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    # 1024x1024 page: rounded white sheet with a light border and a
    # folded top-right corner, app icon centered in its lower part.
    magick -size 1024x1024 xc:none \
        -fill white -stroke '#d4d4d8' -strokewidth 8 \
        -draw "path 'M 208,72 L 648,72 L 840,264 L 840,920 Q 840,952 808,952 L 240,952 Q 208,952 208,920 L 208,104 Q 208,72 240,72 Z'" \
        -fill '#e4e4e7' -draw "path 'M 648,72 L 648,232 Q 648,264 680,264 L 840,264 Z'" \
        \( "$source_icon" -filter Lanczos -resize 440x440 \) \
        -gravity center -geometry +0+96 -composite \
        -depth 8 -define png:color-type=6 "$work/page.png"

    iconset="$work/gadget-document.iconset"
    mkdir "$iconset"
    for size in 16 32 128 256 512; do
        magick "$work/page.png" -filter Lanczos -resize "${size}x${size}" "$iconset/icon_${size}x${size}.png"
        double=$((size * 2))
        magick "$work/page.png" -filter Lanczos -resize "${double}x${double}" "$iconset/icon_${size}x${size}@2x.png"
    done
    iconutil -c icns "$iconset" -o "$icns"
    echo "Document icon: done."

# Generate the menubar tray icon as a macOS template alpha mask (incremental)
asset-tray-icon:
    #!/usr/bin/env bash
    set -euo pipefail
    src="assets/snappy-tray-template-3-44px.png"
    tray="assets/tray-icon/tray-icon-template.png"
    # A fresh clone gives both files the same mtime. That counts as up to
    # date, so `just install` needs ImageMagick only after the source changed.
    if [ -f "$tray" ] && ! [ "$src" -nt "$tray" ]; then
        echo "Tray icon: up to date."
        exit 0
    fi
    echo "Generating tray icon..."
    # First resize to a small template size (44x44 for @2x), then
    # convert to an alpha mask where luminance becomes opacity.
    tmp=$(mktemp /tmp/tray-resized-XXXXXX.png)
    magick "$src" -filter Lanczos -resize 44x44 "$tmp"
    tools/png-to-alpha-mask "$tmp" "$tray"
    rm -f "$tmp"

# The app icon candidates in `assets/app-icon/` (see its README) are
# tracked and not part of `assets`: rebuilding them needs uv, librsvg
# (`rsvg-convert`) and Xcode's Icon Composer.

# Rebuild the app icon candidates in assets/app-icon/ from the Snappy emblem
app-icon-candidates:
    tools/flatten-emblem assets/snappy-emblem-feathered.svg assets/app-icon/snappy-emblem-flat.svg assets/app-icon/snappy-emblem-stacked.svg
    tools/build-app-icons

# The candidate that is the app icon. Changing it needs
# `app-icon-compile` and a commit of `assets/app-icon/compiled/`.
app_icon := "aurora-rise"

# `actool` compiles the Icon Composer document into the asset catalog
# macOS 26 reads (all appearances) and an `.icns` for the bundle's
# `CFBundleIconFile`; its deployment target is the bundle's minimum
# system version (ADR 57). `ictool` renders the Default appearance as
# `app-icon-1024.png`, the source of the document icon.

# Compile the app icon candidate into assets/app-icon/compiled/ (needs Xcode with Icon Composer)
[macos]
app-icon-compile:
    #!/usr/bin/env bash
    set -euo pipefail
    ictool="${ICTOOL:-/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool}"
    document="assets/app-icon/{{ app_icon }}/{{ app_icon }}.icon"
    out="assets/app-icon/compiled"
    min_macos=$(tr -d '[:space:]' < packaging/macos/min-macos)
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    # `--app-icon` names the icon inside the catalog; the document is
    # copied under that name so the two agree.
    cp -R "$document" "$work/AppIcon.icon"
    xcrun actool "$work/AppIcon.icon" --compile "$work" --app-icon AppIcon --include-all-app-icons \
        --enable-on-demand-resources NO --development-region en --target-device mac \
        --minimum-deployment-target "$min_macos" --platform macosx \
        --output-partial-info-plist "$work/partial.plist" --errors --output-format human-readable-text
    mkdir -p "$out"
    cp "$work/Assets.car" "$work/AppIcon.icns" "$out/"
    # ictool writes 16 bits per channel; the 8-bit copy is a third of
    # the size and all the platform icons need.
    "$ictool" "$document" --export-image --output-file "$work/render.png" --platform macOS \
        --rendition Default --width 1024 --height 1024 --scale 1
    magick "$work/render.png" -depth 8 -define png:color-type=6 "$out/app-icon-1024.png"
    oxipng -o max --strip safe --quiet "$out/app-icon-1024.png"
    echo "Compiled {{ app_icon }} into $out."

# The DMG background in `assets/dmg-background/` (see its README,
# ADR 72) is tracked and not part of `assets`: its picture comes from an
# image model, and `sips` and `tiffutil`, which make the TIFF from it,
# come with macOS in whatever version it has.

# Rebuild the DMG background's scene and TIFF in assets/dmg-background/ (macOS)
[macos]
dmg-background:
    tools/build-dmg-background scene
    tools/build-dmg-background tiff

# The README banner in `assets/readme-banner/` (see its README) is
# tracked and not part of `assets`: a browser and ImageMagick render it,
# in whatever version is installed (ADR 72). `CHROMIUM` names another
# Chromium-based browser.

# Render the README banner in assets/readme-banner/ from its HTML (needs a Chromium-based browser)
readme-banner:
    #!/usr/bin/env bash
    set -euo pipefail
    browser="${CHROMIUM:-}"
    for candidate in chromium chromium-browser google-chrome \
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"; do
        if [ -z "$browser" ] && command -v "$candidate" >/dev/null; then
            browser="$candidate"
        fi
    done
    if [ -z "$browser" ]; then
        echo "Error: no Chromium-based browser found. Name one in CHROMIUM." >&2
        exit 1
    fi
    banner="assets/readme-banner/readme-banner"
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    # The layout is 1600x680. The scale makes the picture 2048 pixels
    # wide, twice the width GitHub shows a README at. The window is taller
    # than the banner and the picture is cropped to it. With the GPU,
    # Chromium left out parts of the picture.
    # The mock keychain keeps Chrome away from the user's on macOS.
    "$browser" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1.28 \
        --default-background-color=00000000 --window-size=1600,900 --virtual-time-budget=5000 \
        --allow-file-access-from-files --user-data-dir="$work/profile" --use-mock-keychain \
        --screenshot="$work/banner.png" "file://$PWD/$banner.html"
    magick "$work/banner.png" -crop 2048x870+0+0 +repage -quality 92 \
        -define webp:method=6 -define webp:alpha-quality=100 "$work/banner.webp"
    mv "$work/banner.webp" "$banner.webp"
    echo "Rendered $banner.webp."

# Used by the nighttime detection code to compute sunset/sunrise times
# for the user's timezone.

# Parse IANA zone.tab into a timezone → [lat, lon] JSON lookup table (incremental)
asset-timezone-data:
    #!/usr/bin/env bash
    set -euo pipefail
    src="/usr/share/zoneinfo/zone.tab"
    dst="assets/mascot/timezone-coordinates.json"

    if [ ! -f "$src" ]; then
        echo "Error: $src not found. This recipe requires the system timezone database."
        exit 1
    fi

    if [ -f "$dst" ] && [ "$dst" -nt "$src" ]; then
        echo "Timezone data: up to date."
        exit 0
    fi

    echo "Generating timezone coordinate data..."
    tools/generate-timezone-coords "$src" > "$dst"
    echo "Timezone data: done."

# Download the DuckDuckGo bang database into the bangs
# gadget's bundled assets directory. The WASM guest reads the
# file via the `assets::read` host import as a fallback when
# the gadget cannot fetch a fresh copy from DDG at runtime.
# The file ships inside the `.torchsnap` archive produced by
# `just bundle-gadget app-torchsnap-bangs`.

# The URL is overridable so the recipe tests can serve a response
# without the network.
bang_url := env("TORCHSNAP_BANG_URL", "https://duckduckgo.com/bang.js")

# The download lands in a temporary file next to its destination and
# replaces it only when it is a list of bangs with the fields the gadget
# deserializes (`BangEntry`), so an error page or a captive portal cannot
# overwrite a good fallback. The file sits in the gadget directory, which
# `bundle-gadget` packs without a whitelist, so the trap removes it.

# Download DuckDuckGo bang database into gadgets/app-torchsnap-bangs/assets/
asset-bang-data:
    #!/usr/bin/env bash
    set -euo pipefail
    dst="gadgets/app-torchsnap-bangs/assets/bang.json"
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

# `bundle-gadget app-torchsnap-bangs` calls this, so a release never
# packs the gadget without its fallback. An existing file is kept, also
# an old one: `just asset-bang-data` refreshes it.

# Download the bang database unless gadgets/app-torchsnap-bangs/assets/bang.json exists
[private]
ensure-bang-data:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ -s gadgets/app-torchsnap-bangs/assets/bang.json ]; then
        echo "Bang data: present."
    else
        "{{ just_executable() }}" --justfile "{{ justfile() }}" --working-directory . asset-bang-data
    fi

# The Linux icon is the app icon in a rounded square with a margin.
# Its outputs in `packaging/linux/icons/` are tracked like the macOS
# icon (ADR 72), and rebuilding needs `rsvg-convert` (librsvg).

# Rebuild the Linux app icon (SVG and PNG sizes) in packaging/linux/icons/ from the app icon
app-icon-linux:
    tools/build-linux-icon --source "assets/app-icon/{{ app_icon }}/{{ app_icon }}.svg"
