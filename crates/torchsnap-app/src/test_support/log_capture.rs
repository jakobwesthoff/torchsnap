// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads the debug records the app logs, per test thread.

/// A record of the `log` crate as the console would receive it.
#[derive(Debug, Clone)]
pub struct Captured {
    pub level: log::Level,
    pub target: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl Captured {
    pub fn field(&self, key: &str) -> &str {
        self.fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
            .unwrap_or_else(|| panic!("no field {key} in {:?}", self.fields))
    }
}

thread_local! {
    static CAPTURED: std::cell::RefCell<Vec<Captured>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Pairs(Vec<(String, String)>);

impl<'kvs> log::kv::VisitSource<'kvs> for Pairs {
    fn visit_pair(
        &mut self,
        key: log::kv::Key<'kvs>,
        value: log::kv::Value<'kvs>,
    ) -> Result<(), log::kv::Error> {
        self.0.push((key.to_string(), value.to_string()));
        Ok(())
    }
}

/// Keeps the records of the app and of the ui crate it is built on, per
/// thread, so parallel tests read only what their own thread logged.
struct CapturingLogger;

impl log::Log for CapturingLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("torchsnap_app")
            || metadata.target().starts_with("torchsnap_ui")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let mut pairs = Pairs(Vec::new());
        torchsnap_base::best_effort::discard(
            record.key_values().visit(&mut pairs),
            "a key-value source that fails to visit leaves the pairs it got",
        );
        CAPTURED.with(|captured| {
            captured.borrow_mut().push(Captured {
                level: record.level(),
                target: record.target().to_owned(),
                message: record.args().to_string(),
                fields: pairs.0,
            });
        });
    }

    fn flush(&self) {}
}

/// The records this thread logged while `run` ran.
pub fn logged_during(run: impl FnOnce()) -> Vec<Captured> {
    static LOGGER: CapturingLogger = CapturingLogger;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        log::set_logger(&LOGGER).expect("no other logger in the app's test binary");
    });
    // Tests of the app's own logger move the level, so it is set again
    // for every capture.
    log::set_max_level(log::LevelFilter::Debug);
    CAPTURED.with(|captured| captured.borrow_mut().clear());
    run();
    CAPTURED.with(|captured| captured.borrow_mut().drain(..).collect())
}

/// Tests that capture or resolve a stack take this lock: a resolution in
/// another test makes every capture decline for as long as it runs.
pub fn stack_serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
