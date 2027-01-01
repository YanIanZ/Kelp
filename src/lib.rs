#![forbid(unsafe_code)]
pub mod admission;
pub mod auth;
pub mod base;
pub mod building;
pub mod commands;
pub mod devtools;
pub mod dialogs;
pub mod economy;
pub mod effects;
pub mod entities;
pub mod events;
pub mod formats;
pub mod gameplay;
pub mod integrations;
pub mod inventory;
pub mod items;
pub mod messages;
pub mod motion;
pub mod permissions;
pub mod players;
pub mod protocol;
pub mod security;
pub mod social;
pub mod storage;
pub mod testing;
pub mod text;
pub mod worlds;

#[cfg(unix)]
pub mod accounts;
#[cfg(unix)]
pub mod listener;

#[cfg(unix)]
mod logon;

/// Compiles and runs the examples in the developer handbook.
#[cfg(doctest)]
#[doc = include_str!("../docs/HANDBOOK.md")]
pub struct Handbook;
