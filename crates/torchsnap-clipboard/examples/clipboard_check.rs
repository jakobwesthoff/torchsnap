// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The test program of the crate for the Linux VMs and the Mac: watches
//! the clipboard and prints each change, or writes to it and holds the
//! content.
//!
//! ```text
//! clipboard_check <route> watch [--seconds N]
//! clipboard_check <route> write [--text T | --text-file FILE] [--html FILE] [--rtf FILE]
//!                               [--png FILE] [--files PATH...] [--hold S] [--hand-off S]
//! clipboard_check <route> write-text TEXT [--again TEXT --after S] [--hold S] [--hand-off S]
//! clipboard_check x11 take-over-check TEXT --hand-off S
//!     route: data-control or x11 (Linux), mac (macOS)
//! ```
//!
//! `write` offers the own-write marker, as the crate's `write` does. A
//! write is served by this process, so `--hold` keeps it alive for that
//! many seconds; `--hand-off` then hands it to the clipboard manager
//! within that many seconds (x11). `take-over-check` writes `TEXT`
//! through a second `X11Clipboard`, standing in for GPUI's window, and
//! hands off through the first, which takes it over. `--again` writes a
//! second text through the same clipboard `--after` seconds later, so
//! one process writes across an Xwayland restart. The crate's log lines
//! go to standard error, debug included.

#![expect(
    clippy::disallowed_macros,
    reason = "a terminal program prints its findings and its log to the terminal"
)]

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    check::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("clipboard_check runs on Linux and macOS only");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod check {
    use std::error::Error;
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    #[cfg(target_os = "macos")]
    use torchsnap_clipboard::MacClipboard;
    use torchsnap_clipboard::{ClipFormat, ClipboardChange, ClipboardError, OnChange, WatchHandle};
    #[cfg(target_os = "linux")]
    use torchsnap_clipboard::{DataControlClipboard, X11Clipboard};

    // =====================================================================
    // Routes and commands
    // =====================================================================

    enum Clipboard {
        #[cfg(target_os = "linux")]
        DataControl(DataControlClipboard),
        #[cfg(target_os = "linux")]
        X11(X11Clipboard),
        #[cfg(target_os = "macos")]
        Mac(MacClipboard),
    }

    impl Clipboard {
        fn open(route: &str) -> Result<Self, Box<dyn Error>> {
            match route {
                #[cfg(target_os = "linux")]
                "data-control" => Ok(Clipboard::DataControl(DataControlClipboard::connect()?)),
                #[cfg(target_os = "linux")]
                "x11" => Ok(Clipboard::X11(X11Clipboard::new())),
                #[cfg(target_os = "macos")]
                "mac" => Ok(Clipboard::Mac(MacClipboard::new())),
                other => Err(format!("unknown route {other}").into()),
            }
        }

        fn watch(&self, on_change: OnChange) -> Result<WatchHandle, ClipboardError> {
            match self {
                #[cfg(target_os = "linux")]
                Clipboard::DataControl(clipboard) => clipboard.watch(on_change),
                #[cfg(target_os = "linux")]
                Clipboard::X11(clipboard) => clipboard.watch(on_change),
                #[cfg(target_os = "macos")]
                Clipboard::Mac(clipboard) => clipboard.watch(on_change),
            }
        }

        fn write(&self, items: Items) -> Result<(), ClipboardError> {
            match self {
                #[cfg(target_os = "linux")]
                Clipboard::DataControl(clipboard) => clipboard.write(items),
                #[cfg(target_os = "linux")]
                Clipboard::X11(clipboard) => clipboard.write(items),
                #[cfg(target_os = "macos")]
                Clipboard::Mac(clipboard) => clipboard.write(items),
            }
        }

        fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
            match self {
                #[cfg(target_os = "linux")]
                Clipboard::DataControl(clipboard) => clipboard.write_text(text),
                #[cfg(target_os = "linux")]
                Clipboard::X11(clipboard) => clipboard.write_text(text),
                #[cfg(target_os = "macos")]
                Clipboard::Mac(clipboard) => clipboard.write_text(text),
            }
        }

        #[cfg_attr(
            target_os = "macos",
            expect(unused_variables, reason = "only the x11 route hands off")
        )]
        fn hand_off(&self, seconds: u64) -> Result<(), Box<dyn Error>> {
            match self {
                #[cfg(target_os = "linux")]
                Clipboard::X11(clipboard) => {
                    clipboard.hand_off(Duration::from_secs(seconds));
                    println!("{} handed off", timestamp());
                    Ok(())
                }
                _ => Err("only the x11 route hands off".into()),
            }
        }
    }

    pub(super) fn main() -> ExitCode {
        log::set_logger(&STDERR_LOG).expect("the logger is set once, here");
        log::set_max_level(log::LevelFilter::Debug);
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        match run(&arguments) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                let mut message = error.to_string();
                let mut source = error.source();
                while let Some(cause) = source {
                    message.push_str(&format!(": {cause}"));
                    source = cause.source();
                }
                eprintln!("clipboard_check: {message}");
                ExitCode::FAILURE
            }
        }
    }

    fn run(arguments: &[String]) -> Result<(), Box<dyn Error>> {
        let [route, command, options @ ..] = arguments else {
            return Err(
                "usage: clipboard_check <route> <command> [options], see the source".into(),
            );
        };
        let options = Options::parse(options)?;
        let clipboard = Clipboard::open(route)?;
        match command.as_str() {
            "watch" => {
                let handle = clipboard.watch(Box::new(print_change))?;
                println!("{} watching", timestamp());
                match options.seconds {
                    Some(seconds) => hold(seconds),
                    None => loop {
                        hold(3600);
                    },
                }
                drop(handle);
                println!("{} stopped", timestamp());
            }
            "write" => {
                clipboard.write(options.items()?)?;
                println!("{} written", timestamp());
                hold(options.hold);
                if let Some(seconds) = options.hand_off {
                    clipboard.hand_off(seconds)?;
                }
            }
            "write-text" => {
                let text = options
                    .free
                    .first()
                    .ok_or("write-text needs the text as its argument")?;
                clipboard.write_text(text)?;
                println!("{} written", timestamp());
                if let Some(again) = &options.again {
                    let after = options.after.ok_or("--again needs --after S")?;
                    hold(after);
                    clipboard.write_text(again)?;
                    println!("{} written again", timestamp());
                }
                hold(options.hold);
                if let Some(seconds) = options.hand_off {
                    clipboard.hand_off(seconds)?;
                }
            }
            #[cfg(target_os = "linux")]
            "take-over-check" => {
                let text = options
                    .free
                    .first()
                    .ok_or("take-over-check needs the text as its argument")?;
                let seconds = options
                    .hand_off
                    .ok_or("take-over-check needs --hand-off S")?;
                // Another owner window of this process, as GPUI's is.
                let stand_in = X11Clipboard::new();
                stand_in.write_text(text)?;
                println!("{} written by the stand-in", timestamp());
                clipboard.hand_off(seconds)?;
            }
            other => return Err(format!("unknown command {other}").into()),
        }
        Ok(())
    }

    // =====================================================================
    // Options
    // =====================================================================

    /// The formats of a write with their bytes.
    type Items = Vec<(ClipFormat, Vec<u8>)>;

    #[derive(Default)]
    struct Options {
        seconds: Option<u64>,
        hold: u64,
        hand_off: Option<u64>,
        again: Option<String>,
        after: Option<u64>,
        text: Option<String>,
        text_file: Option<PathBuf>,
        html: Option<PathBuf>,
        rtf: Option<PathBuf>,
        png: Option<PathBuf>,
        files: Vec<String>,
        /// Arguments that belong to no option, such as the text of
        /// `write-text`.
        free: Vec<String>,
    }

    impl Options {
        fn parse(arguments: &[String]) -> Result<Self, Box<dyn Error>> {
            let mut options = Options::default();
            let mut arguments = arguments.iter();
            while let Some(argument) = arguments.next() {
                let mut value = || {
                    arguments
                        .next()
                        .cloned()
                        .ok_or_else(|| format!("{argument} needs a value"))
                };
                match argument.as_str() {
                    "--seconds" => options.seconds = Some(value()?.parse()?),
                    "--hold" => options.hold = value()?.parse()?,
                    "--hand-off" => options.hand_off = Some(value()?.parse()?),
                    "--again" => options.again = Some(value()?),
                    "--after" => options.after = Some(value()?.parse()?),
                    "--text" => options.text = Some(value()?),
                    "--text-file" => options.text_file = Some(value()?.into()),
                    "--html" => options.html = Some(value()?.into()),
                    "--rtf" => options.rtf = Some(value()?.into()),
                    "--png" => options.png = Some(value()?.into()),
                    // Every argument up to the next option is a path.
                    "--files" => {
                        for path in arguments.by_ref() {
                            if path.starts_with("--") {
                                return Err(format!("put --files last, before {path}").into());
                            }
                            options.files.push(path.clone());
                        }
                    }
                    other if other.starts_with("--") => {
                        return Err(format!("unknown option {other}").into());
                    }
                    other => options.free.push(other.to_owned()),
                }
            }
            Ok(options)
        }

        /// The formats `write` puts on the clipboard, read from the files
        /// the options name.
        fn items(&self) -> Result<Items, Box<dyn Error>> {
            let mut items = Vec::new();
            if let Some(text) = &self.text {
                items.push((ClipFormat::Text, text.clone().into_bytes()));
            }
            if let Some(path) = &self.text_file {
                items.push((ClipFormat::Text, std::fs::read(path)?));
            }
            if let Some(path) = &self.html {
                items.push((ClipFormat::Html, std::fs::read(path)?));
            }
            if let Some(path) = &self.rtf {
                items.push((ClipFormat::Rtf, std::fs::read(path)?));
            }
            if !self.files.is_empty() {
                let absolute: Vec<String> = self
                    .files
                    .iter()
                    .map(|path| {
                        std::path::absolute(path).map(|path| path.to_string_lossy().into_owned())
                    })
                    .collect::<Result<_, _>>()?;
                items.push((ClipFormat::Files, serde_json::to_vec(&absolute)?));
            }
            if let Some(path) = &self.png {
                items.push((ClipFormat::Image, std::fs::read(path)?));
            }
            Ok(items)
        }
    }

    // =====================================================================
    // Output
    // =====================================================================

    /// One line per change, then one indented line per format, in the
    /// layout of the prototype's watch logs.
    fn print_change(change: ClipboardChange) {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed) + 1;
        let origin = &change.origin;
        println!(
            "{} #{number} change: own_write={} concealed={} transient={} auto_generated={} source_app={:?}",
            timestamp(),
            origin.own_write,
            origin.concealed,
            origin.transient,
            origin.auto_generated,
            origin.source_app,
        );
        for (format, bytes) in &change.formats {
            println!(
                "    {format:?}: {} bytes: {}",
                bytes.len(),
                preview(*format, bytes)
            );
        }
    }

    fn preview(format: ClipFormat, bytes: &[u8]) -> String {
        match format {
            ClipFormat::Image => {
                let hex: String = bytes
                    .iter()
                    .take(16)
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                format!("hex {hex}")
            }
            _ => {
                let text: String = String::from_utf8_lossy(bytes).chars().take(120).collect();
                format!("{:?}", text)
            }
        }
    }

    fn timestamp() -> String {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        format!(
            "{}.{:03}",
            since_epoch.as_secs(),
            since_epoch.subsec_millis()
        )
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the program holds its process alive while a write is served or a watch runs"
    )]
    fn hold(seconds: u64) {
        std::thread::sleep(Duration::from_secs(seconds));
    }

    struct StderrLog;

    static STDERR_LOG: StderrLog = StderrLog;

    impl log::Log for StderrLog {
        fn enabled(&self, _metadata: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            eprintln!(
                "{} {} {}: {}",
                timestamp(),
                record.level(),
                record.target(),
                record.args()
            );
        }

        fn flush(&self) {}
    }
}
