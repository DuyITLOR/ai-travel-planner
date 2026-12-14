//! PA#2 plans, read by `GET /plans/{planId}` (docs/contract/save-plan.md section 4.8). Their save
//! is retired (section 0); a schedule reaches a group through `POST /itineraries`. `validator`
//! keeps the VND bound and costs other features use.

pub mod model;
pub mod store;
pub mod validator;
