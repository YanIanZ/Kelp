#![forbid(unsafe_code)]
pub mod admission;
pub mod auth;
pub mod building;
pub mod motion;
pub mod protocol;

#[cfg(unix)]
pub mod accounts;
#[cfg(unix)]
pub mod listener;

#[cfg(unix)]
mod logon;
