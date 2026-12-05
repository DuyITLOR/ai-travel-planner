//! The planning agent (F5, thin slice): `/agent/suggest` and `/agent/schedule`.
//! Contract: docs/contract/agent.md.

pub mod llm;
pub mod model;
pub mod planner;
pub mod run;
pub mod store;
pub mod tools;
pub mod validator;
