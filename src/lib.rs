//! `sprcode`: AI coding agent for the terminal. Behaviour: `spec/`.
//!
//! This library is the inside of the `sprcode` program, not an API to build
//! on: any item may change or go in any release. Semantic versioning covers
//! the command line, the configuration and the protocol of the server.

pub mod agents;
pub mod child;
pub mod cli;
pub mod client;
pub mod clock;
pub mod command;
pub mod commit;
pub mod complete;
pub mod config;
pub mod context;
pub mod error;
pub mod events;
pub mod files;
pub mod frontmatter;
pub mod git;
pub mod highlight;
pub mod image;
pub mod log;
pub mod lsp;
pub mod mcp;
pub mod output;
pub mod paths;
pub mod permissions;
pub mod protocol;
pub mod provider;
pub mod report;
pub mod runtime;
pub mod scratch;
pub mod secrets;
pub mod server;
pub mod session;
pub mod skills;
pub mod startup;
pub mod sync;
pub mod text;
pub mod tools;
pub mod tui;
pub mod turn;
