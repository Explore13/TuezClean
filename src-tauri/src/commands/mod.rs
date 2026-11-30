//! Thin IPC layer. Commands validate input, call a service, and return typed results.
//! No business logic lives here.

pub mod alerts;
pub mod app;
pub mod cleanup;
pub mod devtools;
pub mod duplicates;
pub mod files;
pub mod finder;
pub mod index;
pub mod organize;
pub mod permissions;
pub mod scan;
pub mod settings;
pub mod smart;
