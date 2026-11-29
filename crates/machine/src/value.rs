use std::fmt::{self, Display, Formatter};

#[derive(Debug)]
pub enum Value {
    Int(i64),
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(value) => write!(f, "{value}"),
        }
    }
}
