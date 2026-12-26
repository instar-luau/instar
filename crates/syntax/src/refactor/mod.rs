mod inline;
mod position;
mod variable;

pub use self::{
    inline::inline_variable,
    variable::{Extraction, extract_variable},
};
