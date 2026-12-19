//! Direct messages between two users and trip invites sent in them: docs/contract/messages.md.
//!
//! Who may message whom (section 1) is decided by the store: in Postgres by
//! `private.can_message` of `supabase/migrations/*_create_direct_messages.sql`, in memory by the
//! same rule. A trip invite's name and token are copied from the trip by the store, never taken
//! from the request.

pub mod model;
pub mod pg;
pub mod store;
