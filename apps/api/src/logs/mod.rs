//! The api's log lines kept in Postgres (docs/contract/agent.md 4.10 "Dòng log được lưu") and
//! searched by one id by admins (docs/contract/admin.md 5.18). `logging::StoredLogLayer` hands
//! each line to a `LogSink` without waiting; one `LogWriter` task inserts the queued lines in
//! batches into a `LogStore` (`PgLogStore` in production, `InMemoryLogStore` in tests).

pub mod model;
pub mod pg;
pub mod store;
pub mod writer;

/// The target of every line logged by this module. Such a line is never stored: storing it would
/// queue another line for the writer that logged it.
pub const TARGET: &str = module_path!();
