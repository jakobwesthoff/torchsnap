# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Releases are built, signed, notarized and published from a developer
# Mac, so no signing credentials ever reach GitHub (ADR 0024).
# A release takes two steps:
#
#   just release-build <version>    checks, builds and stages the DMG
#   just release-publish <version>  tags, pushes and creates the release
#
# The split leaves room to try the staged DMG before anything becomes
# public. `release-build` records version, commit and checksum of what it
# staged in `release.json`, and `release-publish` refuses to publish
# anything else.
#
# Version bump and CHANGELOG section are prepared by hand and committed
# before `release-build`; both recipes only check them.
#
# The release is signed and published from the Mac, and so is the whole
# build. `release-build` first has the Linux files: it takes the ones
# staged in `target/release-dist-linux/` when they belong to this
# version and commit and are unchanged, and otherwise runs
# `release-build-linux`, which builds the AppImage and the tarball of each
# architecture in a container of that architecture (Docker or podman),
# signs the AppImage inside it and stages the files. A Linux machine can
# stage them as well: run `just release-build-linux <version>` there and
# copy the directory to the same place on the Mac. No feed ever names one
# platform only.

# Where `release-build` stages what `release-publish` uploads.
RELEASE_DIST := "target/release-dist"

# Where `release-build-linux` stages the Linux files and where
# `release-build` on the Mac expects them.
LINUX_RELEASE_DIST := "target/release-dist-linux"

# The architectures every release has Linux files for, as `uname -m`
# spells them.
LINUX_ARCHES := "x86_64 aarch64"

# The published 0.16.0 update archive is the real archive that the ignored
# tests of the updater's verification and extraction read. The pin is the
# SHA-256 GitHub reports for that asset.
REAL_ARCHIVE_URL := "https://github.com/jakobwesthoff/torchsnap/releases/download/v0.16.0/Torchsnap.app.tar.gz"
REAL_ARCHIVE_SHA256 := "f87bbc3d922dc86e80d900556d1182548b6404bf24285206bca1898b1cf38872"

# Where downloads for the release steps are kept between runs, outside the
# checkout. Empty means `$HOME/.cache/torchsnap/release`.
RELEASE_CACHE := env('TORCHSNAP_RELEASE_CACHE', '')

# The feed installed apps read. `release-build` compares it with the
# version being built.
RELEASE_FEED_URL := "https://torchsnap.app/updates/latest.json"
RELEASE_REPO := "jakobwesthoff/torchsnap"
WEBSITE_REPO := "jakobwesthoff/torchsnap-web"

# Signing identity, notarization key and updater key live outside the
# repository, in the file that `tools/with-release-env` reads. The file
# sets APPLE_SIGNING_IDENTITY, APPLE_API_ISSUER, APPLE_API_KEY,
# APPLE_API_KEY_PATH, TORCHSNAP_UPDATER_KEY_PATH and
# TORCHSNAP_UPDATER_KEY_PASSWORD, the updater key's password.

# Check that the app crate and its Cargo.lock entry carry the given release version
release-check-version version:
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{ version }}"
    fail() { echo "release-check-version: $*" >&2; exit 1; }

    # The app crate carries the version of Torchsnap; core, platform and
    # ui keep their own. `Cargo.lock` has to agree, or `--locked` builds
    # in CI would see a different tree than this one. The bundle's
    # Info.plist takes its version from `tools/bundle-app`, and
    # `release-build` checks the finished bundle.
    cargo_version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ "$cargo_version" = "$version" ] \
        || fail "crates/torchsnap-app/Cargo.toml has version '$cargo_version', expected $version"
    lock_version=$(awk '/^name = "torchsnap-app"$/ { found = 1; next } found && /^version = / { gsub(/"/, "", $3); print $3; exit }' Cargo.lock)
    [ "$lock_version" = "$version" ] \
        || fail "Cargo.lock has version '$lock_version' for torchsnap-app, expected $version"

# Download the published 0.16.0 update archive and run the ignored tests that verify and unpack it
release-real-archive-tests:
    #!/usr/bin/env bash
    set -euo pipefail
    fail() { echo "release-real-archive-tests: $*" >&2; exit 1; }

    cache="{{ RELEASE_CACHE }}"
    if [ -z "$cache" ]; then
        [ -n "${HOME:-}" ] || fail "HOME is unset; set TORCHSNAP_RELEASE_CACHE"
        cache="$HOME/.cache/torchsnap/release"
    fi
    dir="$cache/real-archives/0.16.0"
    archive="$dir/Torchsnap.app.tar.gz"
    mkdir -p "$dir"
    sha256_of() { shasum -a 256 "$1" | cut -d' ' -f1; }

    part=""
    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"; [ -z "$part" ] || rm -f "$part"' EXIT

    # A cached file that does not match the pin is stale or damaged, so it
    # is fetched again.
    if [ -f "$archive" ] && [ "$(sha256_of "$archive")" != "{{ REAL_ARCHIVE_SHA256 }}" ]; then
        rm -f "$archive"
    fi
    if [ ! -f "$archive" ]; then
        # The download lands under a name of its own and moves into place
        # once it matches the pin, so an interrupted or concurrent run never
        # leaves or reads half an archive.
        part=$(mktemp "$dir/Torchsnap.app.tar.gz.XXXXXX")
        curl -fsSL --retry 2 --max-time 900 -o "$part" "{{ REAL_ARCHIVE_URL }}" \
            || fail "could not download {{ REAL_ARCHIVE_URL }}"
        actual=$(sha256_of "$part")
        [ "$actual" = "{{ REAL_ARCHIVE_SHA256 }}" ] \
            || fail "the download has SHA-256 $actual, expected {{ REAL_ARCHIVE_SHA256 }}"
        mv "$part" "$archive"
        part=""
    fi

    # The output goes to a file and not through a pipe: the kache engine
    # that cargo starts inherits a pipe and keeps it open, so a pipeline
    # would never end.
    log="$scratch/cargo-test.log"
    if ! TORCHSNAP_REAL_UPDATE_ARCHIVE="$archive" \
        cargo test -p torchsnap-updates real_0_16_0_archive -- --ignored >"$log" 2>&1; then
        cat "$log" >&2
        fail "the real-archive tests failed"
    fi

    # A filter that matches nothing makes cargo exit 0. The two tests are
    # `real_0_16_0_archive_verifies_with_the_embedded_key` and
    # `real_0_16_0_archive_unpacks_under_the_allowlist`.
    passed=$(awk '/^test result: ok\. [0-9]+ passed/ { n += $4 } END { print n + 0 }' "$log")
    if [ "$passed" != 2 ]; then
        cat "$log" >&2
        fail "$passed real-archive tests passed, expected 2"
    fi
    echo "release-real-archive-tests: the real 0.16.0 archive verifies and unpacks"

# The signing tool is compiled before the credentials come into reach of
# any process, so `update-archive` signs with a binary that is already
# there.

# Compile the tool that signs the update archive
[private]
build-sign-update:
    cargo build --release --quiet -p torchsnap-sign-update

# Installed apps replace themselves with the app inside this archive, so
# the copy that comes out of it gets the checks of the bundle. The
# updater key signs the archive, and the app inside verifies it with the
# production key compiled into it, as an installed app does with the
# download.

# Pack the notarized bundle as the update archive and sign it with the updater key (macOS)
[macos]
update-archive: build-sign-update notarized-bundle
    #!/usr/bin/env bash
    set -euo pipefail
    fail() { echo "update-archive: $*" >&2; exit 1; }

    app="{{ BUNDLE_OUT }}/Torchsnap.app"
    archive="{{ BUNDLE_OUT }}/Torchsnap.app.tar.gz"
    version=$(cargo metadata --no-deps --format-version 1 \
        | jq -r '.packages[] | select(.name == "torchsnap-app") | .version')
    [ -n "$version" ] || fail "no torchsnap-app version in cargo metadata"

    rm -f "$archive" "$archive.sig"

    # `COPYFILE_DISABLE` and `--no-xattrs` keep AppleDouble entries out of
    # the archive. They would sit inside the sealed bundle once unpacked.
    COPYFILE_DISABLE=1 tar --no-xattrs -czf "$archive" -C "$(dirname "$app")" Torchsnap.app

    # The variables expand in the child, which has the credentials.
    # shellcheck disable=SC2016
    tools/with-release-env bash -c 'exec cargo run --release --quiet -p torchsnap-sign-update -- \
        --key-file "$TORCHSNAP_UPDATER_KEY_PATH" --version "$1" --file "$2" \
        --pubkey-file packaging/updater/pubkey.txt' _ "$version" "$archive"
    [ -f "$archive.sig" ] || fail "$archive.sig not found"

    # `tar -t` merges AppleDouble entries into the entry they belong to
    # and hides them, so the archive is read entry by entry instead.
    entries=$(python3 -I - "$archive" <<'PY'
    import sys
    import tarfile

    with tarfile.open(sys.argv[1]) as archive:
        for member in archive:
            print(f"{member.mode & 0o777:03o} {member.name}")
    PY
    )
    [ "$(head -1 <<<"$entries")" = "755 Torchsnap.app" ] \
        || fail "the first entry of $archive is not the directory Torchsnap.app with mode 0755"
    [ -z "$(cut -d' ' -f2- <<<"$entries" | grep -vE '^Torchsnap\.app(/|$)' || true)" ] \
        || fail "$archive has entries outside Torchsnap.app"
    [ -z "$(grep -E ' (.*/)?\._' <<<"$entries" || true)" ] \
        || fail "$archive holds AppleDouble (._) entries"

    unpacked=$(mktemp -d)
    trap 'rm -rf "$unpacked"' EXIT
    tar -xzf "$archive" -C "$unpacked"

    # An app with a ticket is one Gatekeeper has to accept in its copy as
    # well. Without one, the notarization was skipped, as for an ad-hoc
    # bundle.
    if xcrun stapler validate -q "$app" 2>/dev/null; then
        tools/check-notarized "$unpacked/Torchsnap.app" --version "$version"
    fi

    "$unpacked/Torchsnap.app/Contents/MacOS/torchsnap" --verify-update "$archive" "$archive.sig" "$version" \
        || fail "the app in $archive rejects its own update archive"
    echo "update-archive: $archive"

# The updater key and its password are the only credentials the Linux
# build needs. The names are reported, never the values.

# Check that the release file or the environment holds the updater key of a release
[private]
[script('tools/with-release-env', 'bash', '-euo', 'pipefail')]
release-check-credentials-linux:
    fail() { echo "release-build-linux: $*" >&2; exit 1; }

    [ -n "${TORCHSNAP_UPDATER_KEY_PATH:-}" ] \
        || fail "TORCHSNAP_UPDATER_KEY_PATH is set neither in the release file nor in the environment (see docs/releasing.md, 'Releasing')"
    [ -n "${TORCHSNAP_UPDATER_KEY_PASSWORD:-}" ] \
        || fail "TORCHSNAP_UPDATER_KEY_PASSWORD is not set"
    [ -f "$TORCHSNAP_UPDATER_KEY_PATH" ] || fail "updater key $TORCHSNAP_UPDATER_KEY_PATH not found"

# The container signs the AppImage, so the release file and the updater
# key are mounted into it read-only, and nothing else of the host's
# credentials. Inside, `tools/with-release-env` hands them to the signing
# command only, as on the Mac. The release file also holds the Apple
# credentials, which no command in the container reads.

# Build the Linux release files in the container, sign the AppImage and stage them for release-build
release-build-linux version: (release-check-version version) release-check-credentials-linux
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{ version }}"
    dist="{{ LINUX_RELEASE_DIST }}"
    fail() { echo "release-build-linux: $*" >&2; exit 1; }

    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] \
        || fail "'$version' is not a semver version such as 0.17.0 or 0.17.0-beta.1"
    [ "$(git rev-parse --abbrev-ref HEAD)" = main ] || fail "not on main"
    [ -z "$(git status --porcelain)" ] || fail "working tree has uncommitted or untracked changes"
    git fetch --quiet origin main
    [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] \
        || fail "main differs from origin/main; pull or push first"

    release_file="${TORCHSNAP_RELEASE_ENV:-${HOME:-}/.config/torchsnap/release.env}"
    [ -f "$release_file" ] || fail "the release file $release_file does not exist (see docs/releasing.md, 'Releasing')"
    key_path=$(tools/with-release-env printenv TORCHSNAP_UPDATER_KEY_PATH)

    read -ra arches <<< "{{ LINUX_ARCHES }}"
    for arch in "${arches[@]}"; do
        tools/linux-container --arch "$arch" \
            --mount "$release_file:/run/torchsnap/release.env:ro" \
            --mount "$key_path:/run/torchsnap/updater.key:ro" \
            --env TORCHSNAP_RELEASE_ENV=/run/torchsnap/release.env \
            --env TORCHSNAP_UPDATER_KEY_PATH=/run/torchsnap/updater.key \
            update-archive tarball
    done

    [ -z "$(git status --porcelain)" ] || fail "the build changed tracked files: $(git status --porcelain | head -5)"

    rm -rf "$dist"
    mkdir -p "$dist"
    sha256_of() { python3 -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$1"; }
    checksums='{}'
    for arch in "${arches[@]}"; do
        for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.AppImage.sig" "Torchsnap-$arch.tar.gz"; do
            [ -f "{{ BUNDLE_OUT }}/$asset" ] || fail "the build left no {{ BUNDLE_OUT }}/$asset"
            cp "{{ BUNDLE_OUT }}/$asset" "$dist/$asset"
        done
        for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.tar.gz"; do
            checksums=$(jq --arg name "$asset" --arg sum "$(sha256_of "$dist/$asset")" '.[$name] = $sum' <<<"$checksums")
        done
    done
    jq -n --arg version "$version" --arg commit "$(git rev-parse HEAD)" --argjson sha256 "$checksums" \
        '{version: $version, commit: $commit, sha256: $sha256}' \
        > "$dist/linux.json"

    echo
    echo "Staged the Linux files for v$version in $dist."
    echo "Copy that directory to the same place on the Mac, then run: just release-build $version"

# A staged set of Linux files fits when it is for this version and this
# commit and its files match the checksums of `linux.json`. A set that does
# not fit is rebuilt, since `release-build-linux` replaces the directory.

# Use the staged Linux files when they fit, else build them in the container
[private]
release-linux-files version:
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{ version }}"
    dist="{{ LINUX_RELEASE_DIST }}"
    fail() { echo "release-build: $*" >&2; exit 1; }
    sha256_of() { python3 -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$1"; }

    # Prints why the staged files do not fit, or nothing when they do.
    read -ra arches <<< "{{ LINUX_ARCHES }}"
    misfit() {
        [ -f "$dist/linux.json" ] || { echo "there are no staged Linux files"; return; }
        [ "$(jq -r .version "$dist/linux.json")" = "$version" ] \
            || { echo "the staged Linux files are for $(jq -r .version "$dist/linux.json")"; return; }
        [ "$(jq -r .commit "$dist/linux.json")" = "$(git rev-parse HEAD)" ] \
            || { echo "the staged Linux files were built from another commit"; return; }
        local arch asset
        for arch in "${arches[@]}"; do
            for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.tar.gz"; do
                [ -f "$dist/$asset" ] || { echo "$dist/$asset is missing"; return; }
                [ "$(sha256_of "$dist/$asset")" = "$(jq -r --arg name "$asset" '.sha256[$name]' "$dist/linux.json")" ] \
                    || { echo "$dist/$asset changed since it was staged"; return; }
            done
            [ -f "$dist/Torchsnap-$arch.AppImage.sig" ] || { echo "$dist/Torchsnap-$arch.AppImage.sig is missing"; return; }
        done
    }

    reason=$(misfit)
    if [ -z "$reason" ]; then
        echo "release-build: using the staged Linux files in $dist"
    else
        echo "release-build: building the Linux files: $reason"
        just release-build-linux "$version"
        reason=$(misfit)
        [ -z "$reason" ] || fail "the Linux build left files that do not fit: $reason"
    fi

# Everything about the release that can be checked before the build starts, so
# a release that cannot succeed fails in seconds. The gadget API and the real
# archive are the slow checks and come last.

# Check the version, the git state, the CHANGELOG and the live feed of a release
[macos]
[private]
release-check version: && (release-check-version version) release-check-credentials release-check-gadget-api release-real-archive-tests
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{ version }}"
    fail() { echo "release-build: $*" >&2; exit 1; }

    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] \
        || fail "'$version' is not a semver version such as 0.17.0 or 0.17.0-beta.1"

    # The release must be built from a commit that is already public, so
    # anyone can check out exactly what was shipped.
    [ "$(git rev-parse --abbrev-ref HEAD)" = main ] || fail "not on main"
    [ -z "$(git status --porcelain)" ] || fail "working tree has uncommitted or untracked changes"
    git fetch --quiet origin main
    [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] \
        || fail "main differs from origin/main; pull or push first"
    if git rev-parse -q --verify "refs/tags/v$version" >/dev/null \
        || git ls-remote --exit-code --tags origin "refs/tags/v$version" >/dev/null; then
        fail "tag v$version already exists"
    fi


    # The section date has to be today, so a section prepared for an
    # earlier attempt gets looked at again.
    today=$(date +%F)
    grep -qxF "## [$version] - $today" CHANGELOG.md \
        || fail "CHANGELOG.md has no section '## [$version] - $today'"
    grep -qF "[$version]: https://github.com/jakobwesthoff/torchsnap/releases/tag/v$version" CHANGELOG.md \
        || fail "CHANGELOG.md has no link definition for [$version]"

    # Installed apps only offer a version greater than their own. A build
    # numbered below what the feed serves is never offered, and nothing
    # else would say so.
    semver_greater() {
        python3 -I - "$1" "$2" <<'PY'
    import sys

    def key(version):
        core, _, pre = version.partition("-")
        numbers = tuple(int(part) for part in core.split("."))
        if not pre:
            return (numbers, 1, ())
        ids = tuple((0, int(i), "") if i.isdigit() else (1, 0, i) for i in pre.split("."))
        return (numbers, 0, ids)

    sys.exit(0 if key(sys.argv[1]) > key(sys.argv[2]) else 1)
    PY
    }
    if [ "${TORCHSNAP_RELEASE_SKIP_FEED_CHECK:-}" = 1 ]; then
        echo "release-build: skipped the live feed check (TORCHSNAP_RELEASE_SKIP_FEED_CHECK=1)"
    else
        feed=$(curl -fsS --max-time 20 "{{ RELEASE_FEED_URL }}") \
            || fail "could not fetch {{ RELEASE_FEED_URL }}; set TORCHSNAP_RELEASE_SKIP_FEED_CHECK=1 to build without the check"
        live_version=$(jq -er .version <<<"$feed") || fail "{{ RELEASE_FEED_URL }} has no version"
        [[ "$live_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]] \
            || fail "the live feed version '$live_version' is not semver"
        semver_greater "$version" "$live_version" \
            || fail "$version is not greater than $live_version, the version the live feed serves"
    fi

# The released copy of the gadget API (`gadgets/released-api/`) is
# refreshed in the release commit, so the copy a later release is
# checked against says what this one shipped.

# Check the live gadget API against the copy in the tree and against the copy of the last release
[private]
release-check-gadget-api:
    #!/usr/bin/env bash
    set -euo pipefail
    fail() { echo "release-build: $*" >&2; exit 1; }

    release_api=gadgets/released-api
    if [ ! -d "$release_api" ]; then
        echo "release-build: no gadgets/released-api in this tree, skipped its gadget API check"
    else
        # A subshell, so its temporary files go with it whichever way it ends.
        (
            api_tmp=$(mktemp -d)
            trap 'rm -rf "$api_tmp"' EXIT
            just api-live-set "$api_tmp"
            drift=$(diff -r "$api_tmp" "$release_api" --exclude=accepted-breaks.toml --exclude=README.md 2>&1 || true)
            if [ -n "$drift" ]; then
                printf '%s\n' "$drift" >&2
                fail "$release_api differs from the live gadget API: run 'just api-snapshot' and commit it with the version bump"
            fi

            # What this release may change is judged against the copy the last
            # release shipped; before 1.0 a new minor is a hard cut that needs
            # no entries in the list (ADR 26). A tag from before the copy existed has none: the
            # copy of the commit that added it stands in, so a copy overwritten
            # together with a break cannot hide the break.
            previous=$(git describe --tags --abbrev=0 --match 'v*' HEAD 2>/dev/null || true)
            if [ -n "$previous" ] && git cat-file -e "$previous:$release_api/accepted-breaks.toml" 2>/dev/null; then
                baseline="$previous"
                baseline_name="$previous"
            else
                baseline=$(git log --diff-filter=A --format=%H -- "$release_api/accepted-breaks.toml" | tail -1)
                [ -n "$baseline" ] || fail "no commit added $release_api/accepted-breaks.toml"
                baseline_name="the first commit that held it (${baseline:0:8})"
            fi
            git archive "$baseline" "$release_api" | tar -x -C "$api_tmp"
            TORCHSNAP_RELEASED_API="$api_tmp/$release_api" \
                cargo test -p torchsnap-gadget-host --test api_compatibility \
                || fail "the gadget API breaks the copy of $baseline_name"
        )
    fi

# The names of the credentials are reported, never their values.

# Check that the release file or the environment holds every credential of a release
[macos]
[private]
[script('tools/with-release-env', 'bash', '-euo', 'pipefail')]
release-check-credentials:
    fail() { echo "release-build: $*" >&2; exit 1; }

    for var in APPLE_SIGNING_IDENTITY APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_PATH TORCHSNAP_UPDATER_KEY_PATH; do
        [ -n "${!var:-}" ] || fail "$var is set neither in the release file nor in the environment (see docs/releasing.md, 'Releasing')"
    done
    [ -n "${TORCHSNAP_UPDATER_KEY_PASSWORD:-}" ] \
        || fail "TORCHSNAP_UPDATER_KEY_PASSWORD is not set"
    [ "$APPLE_SIGNING_IDENTITY" != "-" ] || fail "a release needs a Developer ID, not ad-hoc signing"
    grep -qF "\"$APPLE_SIGNING_IDENTITY\"" < <(security find-identity -v -p codesigning) \
        || fail "signing identity '$APPLE_SIGNING_IDENTITY' is not in the keychain"
    [ -f "$APPLE_API_KEY_PATH" ] || fail "API key file $APPLE_API_KEY_PATH not found"
    [ -f "$TORCHSNAP_UPDATER_KEY_PATH" ] || fail "updater key $TORCHSNAP_UPDATER_KEY_PATH not found"

# `release-check` runs first, then the dependencies build what a release
# ships: the quality cycle, the tool tests, the update archive and the signed and notarized
# DMG. What is left here is staging: the files and the feed.

# Build, sign, notarize and stage the release (checks git, versions, CHANGELOG, live feed)
[macos]
release-build version: (release-check version) (release-linux-files version) fullcycle test-tools update-archive signed-dmg
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{ version }}"
    dist="{{ RELEASE_DIST }}"
    fail() { echo "release-build: $*" >&2; exit 1; }

    # A generator or a build script could have rewritten a tracked file;
    # the shipped build would then not match the tagged commit.
    [ -z "$(git status --porcelain)" ] || fail "the build changed tracked files: $(git status --porcelain | head -5)"

    rm -rf "$dist"
    mkdir -p "$dist"
    dmg="$dist/Torchsnap.dmg"
    archive="$dist/Torchsnap.app.tar.gz"
    cp "{{ BUNDLE_OUT }}/Torchsnap.dmg" "$dmg"
    cp "{{ BUNDLE_OUT }}/Torchsnap.app.tar.gz" "$archive"
    cp "{{ BUNDLE_OUT }}/Torchsnap.app.tar.gz.sig" "$archive.sig"

    # The Linux files were built and checked before the build started
    # (`release-linux-files`) and go out under the names they have.
    linux_dist="{{ LINUX_RELEASE_DIST }}"
    linux_signatures=()
    read -ra arches <<< "{{ LINUX_ARCHES }}"
    for arch in "${arches[@]}"; do
        for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.AppImage.sig" "Torchsnap-$arch.tar.gz"; do
            cp "$linux_dist/$asset" "$dist/$asset"
        done
        linux_signatures+=(--linux-signature "$arch=$dist/Torchsnap-$arch.AppImage.sig")
    done

    sha256=$(shasum -a 256 "$dmg" | cut -d' ' -f1)
    # `release-feed` also checks that the signature names this version
    # and comes from the key in `packaging/updater/pubkey.txt`.
    tools/release-feed \
        --changelog CHANGELOG.md \
        --version "$version" \
        --pub-date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
        --commit "$(git rev-parse HEAD)" \
        --dmg-sha256 "$sha256" \
        --signature "$archive.sig" \
        --pubkey-file packaging/updater/pubkey.txt \
        --min-macos "$(tr -d '[:space:]' < packaging/macos/min-macos)" \
        "${linux_signatures[@]}" \
        --linux-receipt "$linux_dist/linux.json" \
        --repo "{{ RELEASE_REPO }}" \
        > "$dist/release.json" \
        || fail "could not write $dist/release.json"

    [ -z "$(git status --porcelain)" ] || fail "staging changed tracked files: $(git status --porcelain | head -5)"

    echo
    echo "Staged Torchsnap.dmg, the update archive, the Linux files and release.json for v$version in $dist (DMG sha256 $sha256)."
    echo "Try it, then run: just release-publish $version"

# Tag, push and publish the release staged by release-build
[macos]
release-publish version:
    #!/usr/bin/env bash
    set -euo pipefail
    version="{{ version }}"
    dist="{{ RELEASE_DIST }}"
    fail() { echo "release-publish: $*" >&2; exit 1; }

    [ -f "$dist/release.json" ] || fail "nothing staged; run: just release-build $version"
    [ "$(jq -r .version "$dist/release.json")" = "$version" ] \
        || fail "staged release is $(jq -r .version "$dist/release.json"), not $version"
    [ "$(jq -r .commit "$dist/release.json")" = "$(git rev-parse HEAD)" ] \
        || fail "HEAD moved since release-build; build again"
    sha256=$(shasum -a 256 "$dist/Torchsnap.dmg" | cut -d' ' -f1)
    [ "$sha256" = "$(jq -r .dmg_sha256 "$dist/release.json")" ] || fail "$dist/Torchsnap.dmg changed since release-build"
    for asset in Torchsnap.app.tar.gz Torchsnap.app.tar.gz.sig; do
        [ -f "$dist/$asset" ] || fail "$dist/$asset is missing; build again"
    done
    linux_assets=()
    read -ra arches <<< "{{ LINUX_ARCHES }}"
    for arch in "${arches[@]}"; do
        for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.AppImage.sig" "Torchsnap-$arch.tar.gz"; do
            [ -f "$dist/$asset" ] || fail "$dist/$asset is missing; build again"
            linux_assets+=("$dist/$asset")
        done
        for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.tar.gz"; do
            [ "$(shasum -a 256 "$dist/$asset" | cut -d' ' -f1)" = "$(jq -r --arg name "$asset" '.linux_sha256[$name]' "$dist/release.json")" ] \
                || fail "$dist/$asset changed since release-build"
        done
        [ "$(tr -d '[:space:]' < "$dist/Torchsnap-$arch.AppImage.sig")" = "$(jq -r --arg key "linux-$arch" '.platforms[$key].signature' "$dist/release.json")" ] \
            || fail "$dist/Torchsnap-$arch.AppImage.sig does not match release.json; build again"
    done
    [ "$(tr -d '[:space:]' < "$dist/Torchsnap.app.tar.gz.sig")" = "$(jq -r '.platforms["darwin-aarch64"].signature' "$dist/release.json")" ] \
        || fail "$dist/Torchsnap.app.tar.gz.sig does not match release.json; build again"

    [ "$(git rev-parse --abbrev-ref HEAD)" = main ] || fail "not on main"
    [ -z "$(git status --porcelain)" ] || fail "working tree has uncommitted or untracked changes"
    git fetch --quiet origin main
    [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || fail "main differs from origin/main"
    if git rev-parse -q --verify "refs/tags/v$version" >/dev/null \
        || git ls-remote --exit-code --tags origin "refs/tags/v$version" >/dev/null; then
        fail "tag v$version already exists"
    fi

    # Release notes: the CHANGELOG section `release-build` put into
    # release.json, followed by a pointer to the installation guide and
    # the checksum.
    notes="$dist/notes.md"
    jq -r .notes "$dist/release.json" > "$notes"
    [ -s "$notes" ] || fail "release.json has no notes for $version"
    {
        echo
        echo "Installation: https://docs.torchsnap.app/start/installation/"
        echo
        echo "SHA-256 of \`Torchsnap.dmg\`: \`$sha256\`"
        for arch in "${arches[@]}"; do
            for asset in "Torchsnap-$arch.AppImage" "Torchsnap-$arch.tar.gz"; do
                echo
                echo "SHA-256 of \`$asset\`: \`$(jq -r --arg name "$asset" '.linux_sha256[$name]' "$dist/release.json")\`"
            done
        done
    } >> "$notes"

    # A pre-release must not become "latest": the website's download link
    # points at the latest release's Torchsnap.dmg (ADR 0024).
    if [[ "$version" == *-* ]]; then
        release_kind=(--prerelease --latest=false)
    else
        release_kind=(--latest)
    fi

    git tag -a "v$version" -m "Torchsnap $version"
    git push origin "v$version"
    gh release create "v$version" \
        "$dist/Torchsnap.dmg" "$dist/Torchsnap.app.tar.gz" "$dist/Torchsnap.app.tar.gz.sig" \
        "${linux_assets[@]}" \
        "$dist/release.json" \
        --verify-tag --title "Torchsnap $version" --notes-file "$notes" "${release_kind[@]}"

    # `sort` orders by bytes, and `-` comes before `.`.
    expected_assets="Torchsnap-aarch64.AppImage,Torchsnap-aarch64.AppImage.sig,Torchsnap-aarch64.tar.gz,Torchsnap-x86_64.AppImage,Torchsnap-x86_64.AppImage.sig,Torchsnap-x86_64.tar.gz,Torchsnap.app.tar.gz,Torchsnap.app.tar.gz.sig,Torchsnap.dmg,release.json"
    assets=$(gh release view "v$version" --json assets -q '[.assets[].name] | sort | join(",")')
    [ "$assets" = "$expected_assets" ] || fail "release v$version has assets '$assets', expected $expected_assets"
    repo=$(gh repo view --json nameWithOwner -q .nameWithOwner)
    if [[ "$version" != *-* ]]; then
        latest=$(gh api "repos/$repo/releases/latest" -q .tag_name)
        [ "$latest" = "v$version" ] || fail "latest release is $latest, not v$version"
        # The public download URLs only answer for a public repository.
        if [ "$(gh repo view --json visibility -q .visibility)" = PUBLIC ]; then
            for asset in Torchsnap.dmg Torchsnap-x86_64.AppImage Torchsnap-aarch64.AppImage release.json; do
                status=$(curl -sIL -o /dev/null -w '%{http_code}' "https://github.com/$repo/releases/latest/download/$asset")
                [ "$status" = 200 ] || fail "releases/latest/download/$asset answers $status"
            done
        else
            echo "Repository is private; skipped the public download URL checks."
        fi

        # torchsnap.app serves the latest release.json as the update feed
        # and only picks up a new one when it is rebuilt (ADR 0025).
        gh workflow run deploy.yml -R "{{ WEBSITE_REPO }}" \
            || fail "published, but could not start the {{ WEBSITE_REPO }} deploy; start it by hand"
        echo "Started the {{ WEBSITE_REPO }} deploy; waiting for {{ RELEASE_FEED_URL }} to serve v$version."

        # The deploy takes a few minutes. A cache-busting query keeps a
        # cached copy of the old feed from answering.
        timeout="${TORCHSNAP_FEED_POLL_TIMEOUT:-1200}"
        interval="${TORCHSNAP_FEED_POLL_INTERVAL:-30}"
        waited=0
        served=""
        while :; do
            served=$(curl -fsS --max-time 20 "{{ RELEASE_FEED_URL }}?t=$(date +%s)" 2>/dev/null | jq -r '.version // empty' 2>/dev/null || true)
            [ "$served" != "$version" ] || break
            [ "$waited" -lt "$timeout" ] || break
            sleep "$interval"
            waited=$((waited + interval))
        done
        if [ "$served" = "$version" ]; then
            echo "{{ RELEASE_FEED_URL }} serves v$version."
        else
            echo "{{ RELEASE_FEED_URL }} still serves '${served:-nothing}' after $timeout seconds. Check it by hand (docs/releasing.md, 'Making a release') before telling anyone."
        fi
    fi

    echo
    echo "Published https://github.com/$repo/releases/tag/v$version"
