//! Custom console logger for capturing JavaScript console output.

use boa_engine::{Context, JsResult};
use boa_gc::{Finalize, Trace};
use boa_runtime::{ConsoleState, Logger};
use plugin::PluginEventSender;
use types::RuntimeEvent;

/// Custom logger that captures console output and emits plugin events.
///
/// This logger implements boa_runtime's `Logger` trait to intercept
/// all console.log, console.error, etc. calls and forward them as
/// `RuntimeEvent::PluginStdout` or `RuntimeEvent::PluginStderr` events.
///
/// Note: The event sender is wrapped to satisfy Boa's GC requirements.
/// Since we don't store GC-managed values, the Trace impl is empty.
pub struct EventLogger {
    events: PluginEventSender,
}

impl EventLogger {
    /// Creates a new EventLogger with the given event sender.
    pub fn new(events: PluginEventSender) -> Self {
        Self { events }
    }
}

// Implement Finalize (no special cleanup needed)
impl Finalize for EventLogger {
    fn finalize(&self) {}
}

// Implement Trace (no GC-managed fields to trace)
// SAFETY: EventLogger contains no GC-managed values
unsafe impl Trace for EventLogger {
    boa_gc::empty_trace!();
}

impl Logger for EventLogger {
    fn log(
        &self,
        msg: String,
        _state: &ConsoleState,
        _context: &mut Context,
    ) -> JsResult<()> {
        let _ = self.events.send(RuntimeEvent::PluginStdout(
            "javascript".to_string(),
            msg,
        ));
        Ok(())
    }

    fn info(
        &self,
        msg: String,
        _state: &ConsoleState,
        _context: &mut Context,
    ) -> JsResult<()> {
        let _ = self.events.send(RuntimeEvent::PluginStdout(
            "javascript".to_string(),
            format!("[info] {}", msg),
        ));
        Ok(())
    }

    fn warn(
        &self,
        msg: String,
        _state: &ConsoleState,
        _context: &mut Context,
    ) -> JsResult<()> {
        let _ = self.events.send(RuntimeEvent::PluginStderr(
            "javascript".to_string(),
            format!("[warn] {}", msg),
        ));
        Ok(())
    }

    fn error(
        &self,
        msg: String,
        _state: &ConsoleState,
        _context: &mut Context,
    ) -> JsResult<()> {
        let _ = self.events.send(RuntimeEvent::PluginStderr(
            "javascript".to_string(),
            msg,
        ));
        Ok(())
    }
}
