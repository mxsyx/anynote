//! Core boundary for the native AnyNote desktop.

#[macro_use]
pub mod i18n;

pub mod backend;
pub mod environment;
pub mod image;
pub mod protocol;
pub mod recovery;

pub mod builtin;
pub mod document_session;

pub mod board;

pub mod asset;

pub mod video;

pub mod workspace;

pub mod management;
