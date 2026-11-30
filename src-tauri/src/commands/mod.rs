//! Thin IPC layer. Commands validate input, call a service, and return typed results.
//! No business logic lives here.

pub mod app;
pub mod permissions;
