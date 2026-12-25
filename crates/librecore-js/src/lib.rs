// SPDX-License-Identifier: GPL-3.0-only
//! Experimental foundation for LibreJS, LibreCore's independent JavaScript engine.
//!
//! Provides a lexer, AST, recursive-descent parser, and bounded tree-walking interpreter with
//! lexical scoping, closures, basic control flow, and step/depth budgets to handle untrusted
//! scripts safely. This is an early language subset, not yet an ECMAScript-conforming runtime.

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod runtime;

pub use ast::{BinaryOp, Expr, Program, Stmt, UnaryOp};
pub use lexer::{tokenize, Token};
pub use parser::parse;
pub use runtime::{eval, eval_with_globals, eval_with_limits, JsError, Limits, NativeFn, Value};
