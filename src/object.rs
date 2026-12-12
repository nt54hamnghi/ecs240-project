use std::fmt::{self, Display};
use std::rc::Rc;

use crate::{ast::stmt::Stmt, value::Value};

pub(crate) const BUILTIN_FUN_NAMES: [&str; 5] =
    ["print", "println", "print_ascii", "println_ascii", "repeat"];

#[derive(Debug, Clone)]
pub enum Object {
    Value(Option<Value>),
    UserFun(Rc<Stmt>),
    BuiltinFun(&'static str),
}

impl Display for Object {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(Some(value)) => Display::fmt(value, f),
            Self::Value(None) => f.write_str("nil"),
            Self::UserFun(stmt) => {
                let (_, fun) = stmt.unwrap_fun();
                write!(f, "<fun {}>", fun.name)
            }
            Self::BuiltinFun(name) => write!(f, "<builtin {name}>"),
        }
    }
}

impl Object {
    #[cfg(test)]
    pub fn unwrap_value(self) -> Value {
        self.into_value().unwrap()
    }

    pub fn unwrap_user_fun(self) -> Rc<Stmt> {
        let Self::UserFun(fun) = self else { panic!() };
        fun
    }
}

impl From<Value> for Object {
    fn from(value: Value) -> Self {
        Self::Value(Some(value))
    }
}

impl From<i64> for Object {
    fn from(value: i64) -> Self {
        Value::from(value).into()
    }
}

impl From<bool> for Object {
    fn from(value: bool) -> Self {
        Value::from(value).into()
    }
}

impl From<char> for Object {
    fn from(value: char) -> Self {
        Value::from(value).into()
    }
}
