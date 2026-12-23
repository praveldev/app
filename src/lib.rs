//! A pravel application in a desktop window, on Tauri 2.
//!
//! A call of the page, `invoke("cats.find", { id: 1 })`, is a handler like any other: it belongs to a controller,
//! and guards, interceptors, pipes and filters run for it in the order of NestJS. Declare one with [`command`](fn@command):
//!
//! ```ignore
//! ControllerBuilder::new("")
//!     .route(command("cats.find").params((command_field("id").to::<u64>(),)).handler(Self::find))
//! ```
//!
//! The promise of the page resolves with what the handler returns, and rejects with the body pravel would send over
//! HTTP, such as `{ statusCode, message, error }`. The guards, interceptors and filters see a context of type
//! [`APP`] and read [`CommandArgs`] from it.
//!
//! The application sends events back with [`WindowEmitter`], which a module gets by importing [`WindowModule`].
//!
//! # Features
//!
//! `desktop`, on by default, brings Tauri and `DesktopApp`, which runs the application in a window. Without it
//! the crate needs no system library, and a test calls the commands with [`RunningApp`] and [`CommandClient`].
//!
//! # Security
//!
//! The pages of the application may call every command; a page from another address may call none, which Tauri
//! refuses before this crate sees the call. Payloads are never logged.

mod args;
mod command;
#[cfg(feature = "desktop")]
mod desktop;
mod emitter;
mod module;
mod server;

pub use args::{
    CallerWindow, CommandArg, CommandArgs, Then, caller_window, command_bytes, command_field,
    command_payload,
};
pub use command::{APP, command};
#[cfg(feature = "desktop")]
pub use desktop::DesktopApp;
pub use emitter::{EmitError, EmittedEvent, WindowEmitter};
pub use module::WindowModule;
#[cfg(feature = "desktop")]
pub use pravel_app_macros::main;
pub use pravel_app_macros::{command, commands};
pub use server::{CommandClient, RunningApp};

/// Compiles the Rust blocks of the README as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

/// Compiles the Rust blocks of the guide as doctests.
#[cfg(all(doctest, feature = "desktop"))]
#[doc = include_str!("../GUIDE.md")]
pub struct GuideDoctests;

/// Compiles the Rust blocks of the agent skill as doctests.
#[cfg(doctest)]
#[doc = include_str!("../skills/pravel-app/SKILL.md")]
pub struct SkillDoctests;
