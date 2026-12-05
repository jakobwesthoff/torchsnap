// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hidden `--verify-update <archive> <sig> <version>` mode.
//!
//! `release-build` runs the release binary in this mode on the archive it
//! is about to publish. It is the same check, with the same compiled-in
//! key, that an installed app applies to the download, so a release that
//! passes is one the new client accepts. The mode runs before any other
//! start step and never opens a window.

use std::path::Path;

use anyhow::Context as _;
use torchsnap_core::updates::engine::RELEASE_PUBLIC_KEY;
use torchsnap_core::updates::{extract, verify};

const FLAG: &str = "--verify-update";

/// Exit code when the arguments are not `<archive> <sig> <version>`.
const USAGE_EXIT: i32 = 2;

/// Runs the mode when the process arguments ask for it. Returns the exit
/// code, or `None` for a normal start.
pub fn run() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with(&args, RELEASE_PUBLIC_KEY)
}

/// [`run`] with the arguments and the key given, for tests.
pub fn run_with(args: &[String], public_key: &str) -> Option<i32> {
    if args.first().map(String::as_str) != Some(FLAG) {
        return None;
    }
    let [_, archive, signature, version] = args else {
        say(
            &mut std::io::stderr(),
            format_args!("usage: torchsnap {FLAG} <archive> <signature file> <version>"),
        );
        return Some(USAGE_EXIT);
    };
    match check(
        Path::new(archive),
        Path::new(signature),
        version,
        public_key,
    ) {
        Ok(()) => {
            say(
                &mut std::io::stdout(),
                format_args!("{archive} is a valid update to {version}"),
            );
            Some(0)
        }
        Err(error) => {
            say(
                &mut std::io::stderr(),
                format_args!("{archive} is not a valid update to {version}: {error:#}"),
            );
            Some(1)
        }
    }
}

/// Writes a line for the release script that runs this mode. The logger
/// does not exist yet at this point of the start, so the line goes to the
/// stream directly. A closed pipe loses the line, not the exit code.
fn say(out: &mut impl std::io::Write, line: std::fmt::Arguments<'_>) {
    torchsnap_core::best_effort::discard(
        writeln!(out, "{line}"),
        "a failed write has nowhere left to be reported",
    );
}

/// What an installed app checks of a download before it touches the
/// installed bundle: the signature, the signed version and the archive's
/// layout, including the version in its `Info.plist`.
fn check(archive: &Path, signature: &Path, version: &str, public_key: &str) -> anyhow::Result<()> {
    let archive = std::fs::read(archive).context("read the archive")?;
    let signature = std::fs::read_to_string(signature).context("read the signature file")?;
    verify::verify_archive(&archive, &signature, public_key, version)
        .context("verify the signature")?;
    let staging = tempfile::tempdir().context("create a staging directory")?;
    extract::extract(&archive, staging.path(), version).context("extract the archive")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write as _;
    use tar::{EntryType, Header};

    use super::*;

    struct Signer {
        public: minisign::PublicKey,
        secret: minisign::SecretKey,
    }

    impl Signer {
        fn new() -> Self {
            let pair = minisign::KeyPair::generate_unencrypted_keypair().expect("system RNG");
            Self {
                public: pair.pk,
                secret: pair.sk,
            }
        }

        fn public_key(&self) -> String {
            STANDARD.encode(self.public.to_box().expect("formats").into_string())
        }

        fn sign(&self, data: &[u8], version: &str) -> String {
            let comment = format!("timestamp:1\tfile:Torchsnap.app.tar.gz\tversion:{version}");
            let signature = minisign::sign(
                Some(&self.public),
                &self.secret,
                data,
                Some(&comment),
                Some("signature from tauri secret key"),
            )
            .expect("unencrypted key signs");
            STANDARD.encode(signature.into_string())
        }
    }

    fn append(builder: &mut tar::Builder<Vec<u8>>, name: &str, kind: EntryType, data: &[u8]) {
        let mut header = Header::new_gnu();
        header.set_path(name).expect("short path");
        header.set_entry_type(kind);
        let executable = kind == EntryType::Directory || name.ends_with("MacOS/torchsnap");
        header.set_mode(if executable { 0o755 } else { 0o644 });
        header.set_size(data.len() as u64);
        header.set_cksum();
        builder.append(&header, data).expect("a Vec takes writes");
    }

    /// A well-formed `Torchsnap.app` archive for `version`.
    fn archive(version: &str) -> Vec<u8> {
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>torchsnap</string>\
             <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
        );
        let mut builder = tar::Builder::new(Vec::new());
        append(&mut builder, "Torchsnap.app", EntryType::Directory, b"");
        append(
            &mut builder,
            "Torchsnap.app/Contents",
            EntryType::Directory,
            b"",
        );
        append(
            &mut builder,
            "Torchsnap.app/Contents/Info.plist",
            EntryType::Regular,
            plist.as_bytes(),
        );
        append(
            &mut builder,
            "Torchsnap.app/Contents/MacOS",
            EntryType::Directory,
            b"",
        );
        append(
            &mut builder,
            "Torchsnap.app/Contents/MacOS/torchsnap",
            EntryType::Regular,
            b"binary",
        );
        let tar = builder.into_inner().expect("a Vec takes writes");
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(&tar).expect("a Vec takes writes");
        gzip.finish().expect("a Vec takes writes")
    }

    struct Files {
        dir: tempfile::TempDir,
        archive: String,
        signature: String,
    }

    fn files(archive: &[u8], signature: &str) -> Files {
        let dir = tempfile::tempdir().expect("temp dir");
        let archive_path = dir.path().join("Torchsnap.app.tar.gz");
        let signature_path = dir.path().join("Torchsnap.app.tar.gz.sig");
        std::fs::write(&archive_path, archive).expect("writes");
        std::fs::write(&signature_path, signature).expect("writes");
        Files {
            archive: archive_path.display().to_string(),
            signature: signature_path.display().to_string(),
            dir,
        }
    }

    fn args(files: &Files, version: &str) -> Vec<String> {
        vec![
            FLAG.into(),
            files.archive.clone(),
            files.signature.clone(),
            version.into(),
        ]
    }

    #[test]
    fn a_normal_start_is_left_alone() {
        assert_eq!(run_with(&[], "key"), None);
        assert_eq!(run_with(&["--other".into(), "x".into()], "key"), None);
    }

    #[test]
    fn a_good_archive_is_accepted() {
        let signer = Signer::new();
        let archive = archive("0.17.0");
        let files = files(&archive, &signer.sign(&archive, "0.17.0"));
        assert_eq!(
            run_with(&args(&files, "0.17.0"), &signer.public_key()),
            Some(0)
        );
        drop(files.dir);
    }

    #[test]
    fn a_flipped_bit_is_refused() {
        let signer = Signer::new();
        let mut archive = archive("0.17.0");
        let signature = signer.sign(&archive, "0.17.0");
        let middle = archive.len() / 2;
        archive[middle] ^= 1;
        let files = files(&archive, &signature);
        assert_eq!(
            run_with(&args(&files, "0.17.0"), &signer.public_key()),
            Some(1)
        );
    }

    #[test]
    fn another_key_is_refused() {
        let signer = Signer::new();
        let archive = archive("0.17.0");
        let files = files(&archive, &signer.sign(&archive, "0.17.0"));
        assert_eq!(
            run_with(&args(&files, "0.17.0"), &Signer::new().public_key()),
            Some(1)
        );
    }

    #[test]
    fn a_version_other_than_the_signed_one_is_refused() {
        let signer = Signer::new();
        let archive = archive("0.17.0");
        let files = files(&archive, &signer.sign(&archive, "0.17.0"));
        assert_eq!(
            run_with(&args(&files, "0.18.0"), &signer.public_key()),
            Some(1)
        );
    }

    #[test]
    fn a_signed_archive_the_extractor_refuses_is_refused() {
        // Signed correctly, but the bundle inside says another version.
        let signer = Signer::new();
        let archive = archive("0.16.0");
        let files = files(&archive, &signer.sign(&archive, "0.17.0"));
        assert_eq!(
            run_with(&args(&files, "0.17.0"), &signer.public_key()),
            Some(1)
        );
    }

    #[test]
    fn an_unreadable_file_is_refused() {
        let signer = Signer::new();
        let archive = archive("0.17.0");
        let mut files = files(&archive, &signer.sign(&archive, "0.17.0"));
        files.archive = "/nonexistent/Torchsnap.app.tar.gz".into();
        assert_eq!(
            run_with(&args(&files, "0.17.0"), &signer.public_key()),
            Some(1)
        );
    }

    #[test]
    fn missing_arguments_are_a_usage_error() {
        assert_eq!(
            run_with(&[FLAG.into(), "only-an-archive".into()], "key"),
            Some(USAGE_EXIT)
        );
    }
}
