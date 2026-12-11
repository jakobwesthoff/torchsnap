# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# This file provides an environment health check that verifies all
# required and optional external tools are installed.

# The sections for macOS only (the app toolchain, the DMG tools) are
# skipped elsewhere, and a missing optional tool is reported without
# failing the run. `doctor` stays out of `fullcycle`: it runs when a
# machine is set up or a recipe fails for a missing program.

# Check that the external tools of this platform are installed
doctor:
    #!/usr/bin/env bash
    set -euo pipefail
    missing=0
    optional_missing=0
    optional=0
    ok=0
    green=$'\033[32m' red=$'\033[31m' yellow=$'\033[33m' reset=$'\033[0m'
    macos=0
    if [ "{{ os() }}" = macos ]; then
        macos=1
    fi
    linux=0
    if [ "{{ os() }}" = linux ]; then
        linux=1
    fi

    # The install hint for a tool a package manager provides: the text
    # given for macOS (a Homebrew command), or on Linux the package name.
    # Distributions have too many package managers to name a command.
    hint() {
        local linux_package="$1" macos_hint="$2"
        if [ "$macos" = 1 ]; then
            printf '%s' "$macos_hint"
        else
            printf 'install the `%s` package of your distribution' "$linux_package"
        fi
    }

    check() {
        local cmd="$1" purpose="$2" install="$3"
        if command -v "$cmd" &>/dev/null; then
            version=""
            for flag in --version -version -V; do
                candidate=$("$cmd" $flag 2>&1 | head -1 || true)
                case "$candidate" in
                    *[Uu]sage*|*[Uu]nknown*|*[Ii]nvalid*|error:*|"") continue ;;
                esac
                version="$candidate"
                break
            done
            if [ -n "$version" ]; then
                printf "  ${green}✓${reset}  %-14s %s\n" "$cmd" "$version"
            else
                printf "  ${green}✓${reset}  %-14s installed\n" "$cmd"
            fi
            ok=$((ok + 1))
        elif [ "$optional" = 1 ]; then
            printf "  ${yellow}-${reset}  %-14s missing — %s\n" "$cmd" "$purpose"
            [ -n "$install" ] && printf "     %-14s install: %s\n" "" "$install"
            optional_missing=$((optional_missing + 1))
        else
            printf "  ${red}✗${reset}  %-14s missing — %s\n" "$cmd" "$purpose"
            [ -n "$install" ] && printf "     %-14s install: %s\n" "" "$install"
            missing=$((missing + 1))
        fi
    }

    # `rust-toolchain.toml` pins the Rust release, and only rustup
    # reads it. A cargo installed any other way ignores the pin.
    echo "Required:"
    check rustup      "installs the Rust release pinned in rust-toolchain.toml" "https://rustup.rs"
    check cargo       "Rust toolchain"              "https://rustup.rs"
    check jq          "read the app version in the bundle and release recipes" "$(hint jq "brew install jq")"
    check shellcheck  "lint shell scripts in \`just lint\`" "$(hint shellcheck "brew install shellcheck")"
    check python3     "tool scripts and their tests under tools/" "$(hint python3 "brew install python")"
    check git         "\`tools/lint-shell\` lists the scripts to lint through git" "$(hint git "xcode-select --install")"
    check rg          "colour-literal scan in \`just lint\`" "$(hint ripgrep "brew install ripgrep")"

    # `tools/toml-get` and `tools/list-bundled-gadgets` read TOML with
    # `tomllib`, which Python has from 3.11.
    if python3 -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null; then
        printf "  ${green}✓${reset}  %-14s 3.11 or newer\n" "python3 tomllib"
        ok=$((ok + 1))
    else
        printf "  ${red}✗${reset}  %-14s missing — Python 3.11 or newer for tools/toml-get\n" "python3 tomllib"
        printf "     %-14s install: %s\n" "" "$(hint python3 "brew install python")"
        missing=$((missing + 1))
    fi

    # The shell recipes start with `#!/usr/bin/env bash`, so the first bash
    # on `PATH` runs them, this recipe included, and may use bash 5
    # features. `stage-bundled-gadgets` already needs `mapfile`, which the
    # 3.2 of macOS's `/bin/bash` lacks.
    if [ "${BASH_VERSINFO[0]}" -ge 5 ]; then
        printf "  ${green}✓${reset}  %-14s bash %s\n" "bash" "$BASH_VERSION"
        ok=$((ok + 1))
    else
        printf "  ${red}✗${reset}  %-14s found bash %s, need bash 5 or newer\n" "bash" "$BASH_VERSION"
        printf "     %-14s install: %s (and put it before /bin/bash on PATH)\n" "" "$(hint bash "brew install bash")"
        missing=$((missing + 1))
    fi

    # The bundle recipes collect the licence texts of the Rust crates and
    # demand the cargo-about version pinned in `packaging/licences`
    # (`tools/generate-licences`).
    check cargo-about "collect the Rust crates' licence texts in the bundle recipes" "just install-cargo-about"
    if command -v cargo-about &>/dev/null; then
        pinned=$(tr -d '[:space:]' < packaging/licences/cargo-about-version)
        found=$(cargo-about --version 2>&1 | head -1 || true)
        if [ "$found" != "cargo-about $pinned" ]; then
            printf "  ${red}✗${reset}  %-14s found \`%s\`, need %s\n" "cargo-about" "$found" "$pinned"
            printf "     %-14s install: %s\n" "" "just install-cargo-about"
            missing=$((missing + 1))
        fi
    fi

    # `just test-workspace` runs the workspace's tests under cargo-nextest
    # (ADR 0051).
    check cargo-nextest "run the workspace tests in \`just test\`, so in \`just fullcycle\`" "just install-nextest"

    # GPUI compiles its Metal shaders with Xcode's `metal`, which on
    # macOS 26 is a separate download.
    if [ "$macos" = 1 ]; then
        echo ""
        echo "macOS app toolchain:"
        # `check` would take the first flag that prints something, and
        # xcodebuild answers `--version` with an error bundle path.
        if xcode=$(xcodebuild -version 2>/dev/null | sed -n 1p) && [ -n "$xcode" ]; then
            printf "  ${green}✓${reset}  %-14s %s\n" "xcodebuild" "$xcode"
            ok=$((ok + 1))
        else
            printf "  ${red}✗${reset}  %-14s missing — Xcode, for the Metal shaders of GPUI and the app icon\n" "xcodebuild"
            printf "     %-14s install: %s\n" "" "install Xcode from the App Store"
            missing=$((missing + 1))
        fi
        if xcrun metal --version &>/dev/null; then
            printf "  ${green}✓${reset}  %-14s installed\n" "metal"
            ok=$((ok + 1))
        else
            printf "  ${red}✗${reset}  %-14s missing — Metal shader compiler of GPUI\n" "metal"
            printf "     %-14s install: %s\n" "" "xcodebuild -downloadComponent MetalToolchain"
            missing=$((missing + 1))
        fi
    fi

    # `tools/verify-bundle --platform linux` reads the executables with
    # readelf and validates the desktop file.
    if [ "$linux" = 1 ]; then
        echo ""
        echo "Linux bundle:"
        check readelf "inspect the executables of the bundle in \`tools/verify-bundle\`" "$(hint binutils "install binutils")"
        check desktop-file-validate "validate the desktop file of the bundle in \`tools/verify-bundle\`" "$(hint desktop-file-utils "install desktop-file-utils")"
    fi

    echo ""
    echo "WASM gadget toolchain:"
    check wasm-tools      "inspect/validate WASM components"  "cargo install wasm-tools"

    # Check that the wasm32-wasip2 target is installed.
    if grep -q wasm32-wasip2 < <(rustup target list --installed 2>/dev/null); then
        printf "  ${green}✓${reset}  %-14s installed\n" "wasm32-wasip2"
        ok=$((ok + 1))
    else
        printf "  ${red}✗${reset}  %-14s missing — Rust compilation target for WASM gadgets\n" "wasm32-wasip2"
        printf "     %-14s install: %s\n" "" "rustup target add wasm32-wasip2"
        missing=$((missing + 1))
    fi

    echo ""
    # `just install` runs the whole asset pipeline.
    echo "Asset pipeline:"
    check curl        "download the DuckDuckGo bang database"    "$(hint curl "brew install curl")"

    # `dmgbuild` runs through uv.
    if [ "$macos" = 1 ]; then
        echo ""
        echo "Release (only \`just release-build\` and the DMG recipes need these):"
        check uv          "run dmgbuild and the tool tests that need packages" "brew install uv"
    fi

    echo ""
    echo "Optional:"
    optional=1
    check magick "regenerate the tray icon after its source changed (ImageMagick 7)" "$(hint imagemagick "brew install imagemagick")"
    check cargo-audit "check Cargo lockfiles in \`just audit\`" "cargo install cargo-audit --locked"
    check cargo-llvm-cov "Rust coverage reports in \`just coverage\`" "cargo install cargo-llvm-cov --locked"

    # cargo-llvm-cov reads the profiles with rustup's llvm-tools, which
    # `rust-toolchain.toml` does not list, so checkouts and CI that never
    # run the coverage recipe do not download it.
    if grep -q '^llvm-tools' < <(rustup component list --installed 2>/dev/null); then
        printf "  ${green}✓${reset}  %-14s installed\n" "llvm-tools"
        ok=$((ok + 1))
    else
        printf "  ${yellow}-${reset}  %-14s missing — rustup component for \`just coverage\`\n" "llvm-tools"
        printf "     %-14s install: %s\n" "" "rustup component add llvm-tools"
        optional_missing=$((optional_missing + 1))
    fi

    echo ""
    bg_green=$'\033[42;30m' bg_red=$'\033[41;37m'
    echo ""
    if [ "$missing" -eq 0 ]; then
        printf "${bg_green} All required tools found, %d optional missing. ${reset}\n" "$optional_missing"
    else
        printf "${bg_red} %d found, %d missing. ${reset}\n" "$ok" "$missing"
        exit 1
    fi
