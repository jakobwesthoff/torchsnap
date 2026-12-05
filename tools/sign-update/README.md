# torchsnap-sign-update

Signs the update archive of a release the way `tauri signer sign` does,
so an installed app checks it with the updater it already has (ADR 0086).

## How it works

The updater downloads `Torchsnap.app.tar.gz`, decodes the feed's
`signature` and the pinned public key, and verifies the archive bytes. The
algorithm (prehashed `ED`) and the layout of the signed comment are part
of the contract with every installed app. The tool therefore checks its
own output with the verifier crate the updater uses before it writes
anything.

The key password comes from the environment only, from
`TORCHSNAP_UPDATER_KEY_PASSWORD` or `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
A flag would show in the process list. No error carries key text or the
password.

## Getting started

1. Release builds run the tool through `just/release.just`, which loads
   the credentials into the environment. To run it by hand, give it the
   key file, the version, the archive and the public key. It writes
   `<archive>.sig`.

   ```sh
   cargo run --release -p torchsnap-sign-update -- \
       --key-file "$TORCHSNAP_UPDATER_KEY_PATH" --version 1.2.3 \
       --file Torchsnap.app.tar.gz --pubkey-file packaging/updater/pubkey.txt
   ```

2. For a rehearsal, write a throwaway key pair without a password.

   ```sh
   cargo run -p torchsnap-sign-update -- --generate-test-key <dir>
   ```

## Where to look next

- `src/main.rs`: the flags.
- `src/lib.rs`: `sign_update` and `generate_test_key`.
- `README.md` at the repository root, "Releasing": the release order.
- ADR 0086: the choice of a repository tool on the minisign crate.
