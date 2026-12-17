// Error types (placeholder — expanded in later phases)

use thiserror::Error;

#[allow(dead_code)]
#[derive(Error, Debug)]
pub enum Error {
    #[error("not yet implemented: {0}")]
    NotImplemented(&'static str),
}
