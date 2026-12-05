// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Span Registry and Host-Side Span Utilities
//
// Spans are explicit, caller-controlled timing regions.
// There are no implicit stacks or thread-local context —
// callers pass parent and span IDs explicitly.
//
// The SpanRegistry is a shared, thread-safe store of open
// spans. It generates unique IDs, records start times, and
// computes durations when spans end.
//
// Logger and SpanGuard provide ergonomic host-side usage
// with RAII-based span lifecycle management.
// =========================================================

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime};

use super::channel::LogSender;
use super::{LogItem, LogItemKind, LogLevel, LogSource, MAX_SPAN_NESTING};

// =========================================================
// Open Span State
// =========================================================

/// An in-flight span that has been started but not yet ended.
struct OpenSpan {
    name: String,
    parent_id: Option<u64>,
    source: LogSource,
    start: Instant,
    start_metadata: Vec<(String, String)>,
    /// Nesting depth: 0 for root spans, 1 for children of root, etc.
    depth: u32,
}

// =========================================================
// CompletedSpan
// =========================================================

/// Returned by `SpanRegistry::end()`. Contains everything
/// needed to construct a `LogItemKind::SpanEnd`.
///
/// This is an internal type — not serialized. The caller
/// converts it into `LogItemKind` via the `From` impl.
pub struct CompletedSpan {
    pub span_id: u64,
    pub name: String,
    pub parent_id: Option<u64>,
    pub depth: u32,
    pub duration_us: u64,
    /// Merged start + end metadata (end wins on key collision).
    pub metadata: Vec<(String, String)>,
    pub source: LogSource,
}

impl From<CompletedSpan> for LogItemKind {
    fn from(span: CompletedSpan) -> Self {
        LogItemKind::SpanEnd {
            span_id: span.span_id,
            name: span.name,
            parent_id: span.parent_id,
            depth: span.depth,
            duration_us: span.duration_us,
            metadata: span.metadata,
        }
    }
}

// =========================================================
// SpanRegistry
// =========================================================

/// Thread-safe registry of open spans.
///
/// Created once and shared via `Arc`. Any part of the app
/// (gadget host imports, bridge, runtime, host code) can
/// start and end spans through this registry.
pub struct SpanRegistry {
    id_gen: AtomicU64,
    open_spans: Mutex<HashMap<u64, OpenSpan>>,
}

impl Default for SpanRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SpanRegistry {
    /// Create an empty span registry.
    pub fn new() -> Self {
        Self {
            id_gen: AtomicU64::new(1),
            open_spans: Mutex::new(HashMap::new()),
        }
    }

    /// Start a new span. Returns `(span_id, depth)`, or `None`
    /// if the nesting depth would exceed `MAX_SPAN_NESTING`.
    pub fn start(
        &self,
        name: String,
        parent_id: Option<u64>,
        source: LogSource,
        metadata: Vec<(String, String)>,
    ) -> Option<(u64, u32)> {
        // Compute depth by walking the parent chain.
        let depth: u32 = if let Some(pid) = parent_id {
            let spans = self.open_spans.lock().expect("span registry not poisoned");
            let parent_depth = self.depth_of(pid, &spans);
            if parent_depth >= MAX_SPAN_NESTING {
                return None;
            }
            parent_depth as u32
        } else {
            0
        };

        let id = self.id_gen.fetch_add(1, Ordering::Relaxed);

        let span = OpenSpan {
            name,
            parent_id,
            source,
            start: Instant::now(),
            start_metadata: metadata,
            depth,
        };

        self.open_spans
            .lock()
            .expect("span registry not poisoned")
            .insert(id, span);

        Some((id, depth))
    }

    /// End a span and return a `CompletedSpan` with duration
    /// and merged metadata. Returns `None` if the span ID is
    /// not found (e.g., already ended or invalid).
    ///
    /// End-metadata is merged with start-metadata. On key
    /// collision, end-metadata wins.
    pub fn end(&self, span_id: u64, end_metadata: Vec<(String, String)>) -> Option<CompletedSpan> {
        let span = self
            .open_spans
            .lock()
            .expect("span registry not poisoned")
            .remove(&span_id)?;

        let duration_us = span.start.elapsed().as_micros() as u64;

        // Merge metadata: start first, then end overwrites.
        let metadata = merge_metadata(span.start_metadata, end_metadata);

        Some(CompletedSpan {
            span_id,
            name: span.name,
            parent_id: span.parent_id,
            depth: span.depth,
            duration_us,
            metadata,
            source: span.source,
        })
    }

    /// Walk the parent chain to compute nesting depth.
    /// Returns 0 for root spans, 1 for children of root, etc.
    fn depth_of(&self, span_id: u64, spans: &HashMap<u64, OpenSpan>) -> usize {
        let mut depth = 0;
        let mut current = Some(span_id);

        while let Some(id) = current {
            if let Some(span) = spans.get(&id) {
                depth += 1;
                current = span.parent_id;
            } else {
                // Parent not found (already ended or root).
                break;
            }
        }

        depth
    }

    /// Number of currently open spans (for testing/diagnostics).
    #[cfg(test)]
    pub fn open_count(&self) -> usize {
        self.open_spans
            .lock()
            .expect("span registry not poisoned")
            .len()
    }
}

/// Merge two metadata lists. `end` entries overwrite `start`
/// entries with the same key.
fn merge_metadata(
    start: Vec<(String, String)>,
    end: Vec<(String, String)>,
) -> Vec<(String, String)> {
    if end.is_empty() {
        return start;
    }
    if start.is_empty() {
        return end;
    }

    let mut merged: HashMap<String, String> = start.into_iter().collect();
    for (key, value) in end {
        merged.insert(key, value);
    }
    merged.into_iter().collect()
}

// =========================================================
// Logger — host-side logging handle
// =========================================================

/// Bundles a `LogSender`, `SpanRegistry`, and `LogSource`
/// for convenient host-side logging and span creation.
///
/// Obtained via `LoggingSystem::logger(source)`.
#[derive(Clone)]
pub struct Logger {
    sender: LogSender,
    registry: std::sync::Arc<SpanRegistry>,
    source: LogSource,
}

impl Logger {
    /// Create a new logger for the given source.
    pub fn new(
        sender: LogSender,
        registry: std::sync::Arc<SpanRegistry>,
        source: LogSource,
    ) -> Self {
        Self {
            sender,
            registry,
            source,
        }
    }

    /// Emit a log message.
    // Sibling of `log_with_meta` below, which `cached_component` uses
    // for the metadata-carrying case; this plain form is exercised only
    // by this crate's tests.
    #[allow(dead_code)]
    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        self.sender.send(LogItem {
            seq: 0,
            timestamp: SystemTime::now(),
            source: self.source.clone(),
            kind: LogItemKind::Message {
                level,
                message: message.into(),
                metadata: vec![],
                span_id: None,
            },
        });
    }

    /// Emit a log message with metadata.
    pub fn log_with_meta(
        &self,
        level: LogLevel,
        message: impl Into<String>,
        metadata: Vec<(String, String)>,
    ) {
        self.sender.send(LogItem {
            seq: 0,
            timestamp: SystemTime::now(),
            source: self.source.clone(),
            kind: LogItemKind::Message {
                level,
                message: message.into(),
                metadata,
                span_id: None,
            },
        });
    }

    /// Emit a log message associated with a span.
    // Sibling of `log` and `log_with_meta` above; lets a caller attach a
    // message to a span it only has the numeric id for, without holding
    // the `SpanGuard`. No in-repo caller needs that combination.
    #[allow(dead_code)]
    pub fn log_in_span(&self, level: LogLevel, message: impl Into<String>, span_id: u64) {
        self.sender.send(LogItem {
            seq: 0,
            timestamp: SystemTime::now(),
            source: self.source.clone(),
            kind: LogItemKind::Message {
                level,
                message: message.into(),
                metadata: vec![],
                span_id: Some(span_id),
            },
        });
    }

    /// Create a span builder for starting a new span.
    pub fn span(&self, name: impl Into<String>) -> SpanBuilder {
        SpanBuilder {
            name: name.into(),
            parent_id: None,
            metadata: vec![],
            logger: self.clone(),
        }
    }
}

// =========================================================
// SpanBuilder — fluent span construction
// =========================================================

/// Builder for starting a span with optional parent and
/// metadata.
pub struct SpanBuilder {
    name: String,
    parent_id: Option<u64>,
    metadata: Vec<(String, String)>,
    logger: Logger,
}

impl SpanBuilder {
    /// Set the parent span for nesting.
    // Sibling of `meta` below, which every span builder call in this
    // crate uses; explicit parenting by numeric id has no in-repo caller
    // because `SpanGuard::child` covers the common case of nesting under
    // a guard already in hand.
    #[allow(dead_code)]
    #[must_use]
    pub fn parent(mut self, parent_id: u64) -> Self {
        self.parent_id = Some(parent_id);
        self
    }

    /// Add a metadata key-value pair.
    #[must_use]
    pub fn meta(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.push((key.into(), value.into()));
        self
    }

    /// Start the span and return an RAII guard.
    ///
    /// Returns `None` if the nesting depth would exceed the
    /// limit. In practice this means the span is silently
    /// skipped, which is acceptable for a diagnostic system.
    ///
    /// Emits a `SpanStart` log item so a consumer can track
    /// open spans in real time.
    pub fn start(self) -> Option<SpanGuard> {
        // Clone name and metadata before passing ownership to
        // the registry — we need them for the span-start item.
        let name = self.name.clone();
        let metadata = self.metadata.clone();
        let parent_id = self.parent_id;

        let (span_id, depth) = self.logger.registry.start(
            self.name,
            self.parent_id,
            self.logger.source.clone(),
            self.metadata,
        )?;

        // Emit span-start log item.
        self.logger.sender.send(LogItem {
            seq: 0,
            timestamp: SystemTime::now(),
            source: self.logger.source.clone(),
            kind: LogItemKind::SpanStart {
                span_id,
                name,
                parent_id,
                depth,
                metadata,
            },
        });

        Some(SpanGuard {
            span_id,
            logger: self.logger,
            ended: false,
        })
    }
}

// =========================================================
// SpanGuard — RAII span lifecycle
// =========================================================

/// RAII guard that ends a span on drop.
///
/// For explicit end-metadata, call `end_with_meta()` which
/// consumes the guard. Otherwise, the span is ended with
/// empty metadata on drop.
pub struct SpanGuard {
    span_id: u64,
    logger: Logger,
    ended: bool,
}

impl SpanGuard {
    /// The span ID for this guard. Useful for creating child
    /// spans or associating log messages.
    // Sibling of `child` and `end_with_meta` below, both of which are
    // used by `cached_component`; no in-repo caller needs the raw id
    // directly.
    #[allow(dead_code)]
    pub fn id(&self) -> u64 {
        self.span_id
    }

    /// Emit a log message associated with this span.
    // Sibling of `child` and `end_with_meta` below; no in-repo caller
    // logs through a `SpanGuard` directly rather than through `Logger`.
    #[allow(dead_code)]
    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        self.logger.sender.send(LogItem {
            seq: 0,
            timestamp: SystemTime::now(),
            source: self.logger.source.clone(),
            kind: LogItemKind::Message {
                level,
                message: message.into(),
                metadata: vec![],
                span_id: Some(self.span_id),
            },
        });
    }

    /// Create a child span builder that auto-parents to this span.
    pub fn child(&self, name: impl Into<String>) -> SpanBuilder {
        SpanBuilder {
            name: name.into(),
            parent_id: Some(self.span_id),
            metadata: vec![],
            logger: self.logger.clone(),
        }
    }

    /// End the span with metadata, consuming the guard.
    pub fn end_with_meta(mut self, metadata: Vec<(String, String)>) {
        self.end_inner(metadata);
    }

    /// Internal end logic shared by drop and end_with_meta.
    fn end_inner(&mut self, metadata: Vec<(String, String)>) {
        if self.ended {
            return;
        }
        self.ended = true;

        if let Some(completed) = self.logger.registry.end(self.span_id, metadata) {
            self.logger.sender.send(LogItem {
                seq: 0,
                timestamp: SystemTime::now(),
                source: completed.source.clone(),
                kind: completed.into(),
            });
        }
    }
}

impl Drop for SpanGuard {
    fn drop(&mut self) {
        self.end_inner(vec![]);
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "spans_tests.rs"]
mod tests;
