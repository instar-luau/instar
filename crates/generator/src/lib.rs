//! Turns what Roblox and Luau publish about themselves into types and documentation.

mod annotations;
mod api;
mod articles;
mod blocks;
mod corrections;
mod declarations;
mod documents;
mod dump;
mod error;
mod generation;
mod guides;
mod inputs;
mod labels;
mod markdown;
mod metadata;
mod reference;

pub use self::{error::Error, generation::generate, inputs::Inputs};
