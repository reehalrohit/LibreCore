// SPDX-License-Identifier: GPL-3.0-only
//! Bounded tree-walking interpreter for the LibreJS foundation.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{BinaryOp, BindingKind, Expr, Stmt, UnaryOp};
use crate::parser::parse;

/// Execution limits enforced on untrusted scripts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_steps: usize,
    pub max_call_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_steps: 100_000,
            max_call_depth: 128,
        }
    }
}

/// Errors produced by lexing, parsing, or executing LibreJS code.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JsError {
    Syntax(String),
    Reference(String),
    Type(String),
    LimitExceeded(&'static str),
}

/// Runtime value in LibreJS.
#[derive(Clone, Debug)]
pub enum Value {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    String(String),
    Function {
        params: Vec<String>,
        body: Vec<Stmt>,
        env: EnvRef,
    },
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Undefined, Self::Undefined) | (Self::Null, Self::Null) => true,
            (Self::Boolean(a), Self::Boolean(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            _ => false,
        }
    }
}

impl Value {
    #[must_use]
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Boolean(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Function { .. } => true,
        }
    }

    #[must_use]
    pub fn to_number(&self) -> f64 {
        match self {
            Self::Undefined => f64::NAN,
            Self::Null => 0.0,
            Self::Boolean(b) => f64::from(u8::from(*b)),
            Self::Number(n) => *n,
            Self::String(s) => {
                let t = s.trim();
                if t.is_empty() {
                    0.0
                } else {
                    t.parse::<f64>().unwrap_or(f64::NAN)
                }
            }
            Self::Function { .. } => f64::NAN,
        }
    }

    #[must_use]
    pub fn to_js_string(&self) -> String {
        match self {
            Self::Undefined => "undefined".to_owned(),
            Self::Null => "null".to_owned(),
            Self::Boolean(b) => b.to_string(),
            Self::Number(n) => {
                if n.is_nan() {
                    "NaN".to_owned()
                } else if n.is_infinite() {
                    if *n > 0.0 {
                        "Infinity".to_owned()
                    } else {
                        "-Infinity".to_owned()
                    }
                } else if *n == 0.0 {
                    "0".to_owned()
                } else {
                    n.to_string()
                }
            }
            Self::String(s) => s.clone(),
            Self::Function { .. } => "[Function]".to_owned(),
        }
    }
}

type EnvRef = Rc<RefCell<Environment>>;

#[derive(Debug)]
struct Binding {
    value: Value,
    is_const: bool,
}

#[derive(Debug)]
pub struct Environment {
    parent: Option<EnvRef>,
    bindings: HashMap<String, Binding>,
}

impl Environment {
    fn new(parent: Option<EnvRef>) -> EnvRef {
        Rc::new(RefCell::new(Self {
            parent,
            bindings: HashMap::new(),
        }))
    }

    fn define(env: &EnvRef, name: String, value: Value, is_const: bool) {
        env.borrow_mut()
            .bindings
            .insert(name, Binding { value, is_const });
    }

    fn get(env: &EnvRef, name: &str) -> Result<Value, JsError> {
        let mut current = Some(Rc::clone(env));
        while let Some(scope) = current {
            let borrowed = scope.borrow();
            if let Some(binding) = borrowed.bindings.get(name) {
                return Ok(binding.value.clone());
            }
            current = borrowed.parent.as_ref().map(Rc::clone);
        }
        Err(JsError::Reference(format!("{name} is not defined")))
    }

    fn assign(env: &EnvRef, name: &str, value: Value) -> Result<Value, JsError> {
        let mut current = Some(Rc::clone(env));
        while let Some(scope) = current {
            let mut borrowed = scope.borrow_mut();
            if let Some(binding) = borrowed.bindings.get_mut(name) {
                if binding.is_const {
                    return Err(JsError::Type(format!(
                        "assignment to constant variable {name}"
                    )));
                }
                binding.value = value.clone();
                return Ok(value);
            }
            let parent = borrowed.parent.as_ref().map(Rc::clone);
            drop(borrowed);
            current = parent;
        }
        Err(JsError::Reference(format!("{name} is not defined")))
    }
}

enum ControlFlow {
    None(Value),
    Return(Value),
}

struct Interpreter {
    limits: Limits,
    steps: usize,
    call_depth: usize,
}

impl Interpreter {
    fn tick(&mut self) -> Result<(), JsError> {
        self.steps += 1;
        if self.steps > self.limits.max_steps {
            return Err(JsError::LimitExceeded("execution step limit exceeded"));
        }
        Ok(())
    }

    fn exec_block(&mut self, stmts: &[Stmt], env: &EnvRef) -> Result<ControlFlow, JsError> {
        let mut last = Value::Undefined;
        for stmt in stmts {
            match self.exec_stmt(stmt, env)? {
                ControlFlow::None(value) => last = value,
                ret @ ControlFlow::Return(_) => return Ok(ret),
            }
        }
        Ok(ControlFlow::None(last))
    }

    fn exec_stmt(&mut self, stmt: &Stmt, env: &EnvRef) -> Result<ControlFlow, JsError> {
        self.tick()?;
        match stmt {
            Stmt::Empty => Ok(ControlFlow::None(Value::Undefined)),
            Stmt::VarDecl { kind, name, init } => {
                let value = match init {
                    Some(expr) => self.eval_expr(expr, env)?,
                    None => Value::Undefined,
                };
                Environment::define(env, name.clone(), value, matches!(kind, BindingKind::Const));
                Ok(ControlFlow::None(Value::Undefined))
            }
            Stmt::FunctionDecl { name, params, body } => {
                let func = Value::Function {
                    params: params.clone(),
                    body: body.clone(),
                    env: Rc::clone(env),
                };
                Environment::define(env, name.clone(), func, false);
                Ok(ControlFlow::None(Value::Undefined))
            }
            Stmt::Return(expr) => {
                let value = match expr {
                    Some(expr) => self.eval_expr(expr, env)?,
                    None => Value::Undefined,
                };
                Ok(ControlFlow::Return(value))
            }
            Stmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                if self.eval_expr(condition, env)?.is_truthy() {
                    self.exec_stmt(then_branch, env)
                } else if let Some(else_branch) = else_branch {
                    self.exec_stmt(else_branch, env)
                } else {
                    Ok(ControlFlow::None(Value::Undefined))
                }
            }
            Stmt::While { condition, body } => {
                let mut last = Value::Undefined;
                while self.eval_expr(condition, env)?.is_truthy() {
                    self.tick()?;
                    match self.exec_stmt(body, env)? {
                        ControlFlow::None(value) => last = value,
                        ret @ ControlFlow::Return(_) => return Ok(ret),
                    }
                }
                Ok(ControlFlow::None(last))
            }
            Stmt::Block(stmts) => {
                let child_env = Environment::new(Some(Rc::clone(env)));
                self.exec_block(stmts, &child_env)
            }
            Stmt::Expr(expr) => Ok(ControlFlow::None(self.eval_expr(expr, env)?)),
        }
    }

    fn eval_expr(&mut self, expr: &Expr, env: &EnvRef) -> Result<Value, JsError> {
        self.tick()?;
        match expr {
            Expr::Undefined => Ok(Value::Undefined),
            Expr::Null => Ok(Value::Null),
            Expr::Bool(b) => Ok(Value::Boolean(*b)),
            Expr::Number(n) => Ok(Value::Number(*n)),
            Expr::String(s) => Ok(Value::String(s.clone())),
            Expr::Ident(name) => Environment::get(env, name),
            Expr::Assign { name, value } => {
                let evaluated = self.eval_expr(value, env)?;
                Environment::assign(env, name, evaluated)
            }
            Expr::Unary { op, expr } => {
                let value = self.eval_expr(expr, env)?;
                match op {
                    UnaryOp::Neg => Ok(Value::Number(-value.to_number())),
                    UnaryOp::Not => Ok(Value::Boolean(!value.is_truthy())),
                }
            }
            Expr::Binary { op, left, right } => {
                if matches!(op, BinaryOp::And) {
                    let l = self.eval_expr(left, env)?;
                    return if l.is_truthy() {
                        self.eval_expr(right, env)
                    } else {
                        Ok(l)
                    };
                }
                if matches!(op, BinaryOp::Or) {
                    let l = self.eval_expr(left, env)?;
                    return if l.is_truthy() {
                        Ok(l)
                    } else {
                        self.eval_expr(right, env)
                    };
                }
                let l = self.eval_expr(left, env)?;
                let r = self.eval_expr(right, env)?;
                Ok(eval_binary(*op, &l, &r))
            }
            Expr::Call { callee, args } => {
                let func = self.eval_expr(callee, env)?;
                let mut evaluated_args = Vec::with_capacity(args.len());
                for arg in args {
                    evaluated_args.push(self.eval_expr(arg, env)?);
                }
                self.call(func, evaluated_args)
            }
        }
    }

    fn call(&mut self, func: Value, args: Vec<Value>) -> Result<Value, JsError> {
        let Value::Function { params, body, env } = func else {
            return Err(JsError::Type("value is not callable".to_owned()));
        };
        self.call_depth += 1;
        if self.call_depth > self.limits.max_call_depth {
            return Err(JsError::LimitExceeded("maximum call stack depth exceeded"));
        }
        let call_env = Environment::new(Some(env));
        for (idx, param) in params.iter().enumerate() {
            let value = args.get(idx).cloned().unwrap_or(Value::Undefined);
            Environment::define(&call_env, param.clone(), value, false);
        }
        let result = self.exec_block(&body, &call_env)?;
        self.call_depth -= 1;
        Ok(match result {
            ControlFlow::None(_) => Value::Undefined,
            ControlFlow::Return(value) => value,
        })
    }
}

fn eval_binary(op: BinaryOp, l: &Value, r: &Value) -> Value {
    match op {
        BinaryOp::Add => match (l, r) {
            (Value::String(_), _) | (_, Value::String(_)) => {
                Value::String(format!("{}{}", l.to_js_string(), r.to_js_string()))
            }
            _ => Value::Number(l.to_number() + r.to_number()),
        },
        BinaryOp::Sub => Value::Number(l.to_number() - r.to_number()),
        BinaryOp::Mul => Value::Number(l.to_number() * r.to_number()),
        BinaryOp::Div => Value::Number(l.to_number() / r.to_number()),
        BinaryOp::Rem => Value::Number(l.to_number() % r.to_number()),
        BinaryOp::StrictEq => Value::Boolean(l == r),
        BinaryOp::StrictNotEq => Value::Boolean(l != r),
        BinaryOp::Eq => Value::Boolean(loose_eq(l, r)),
        BinaryOp::NotEq => Value::Boolean(!loose_eq(l, r)),
        BinaryOp::Lt => Value::Boolean(l.to_number() < r.to_number()),
        BinaryOp::LtEq => Value::Boolean(l.to_number() <= r.to_number()),
        BinaryOp::Gt => Value::Boolean(l.to_number() > r.to_number()),
        BinaryOp::GtEq => Value::Boolean(l.to_number() >= r.to_number()),
        BinaryOp::And | BinaryOp::Or => Value::Undefined,
    }
}

fn loose_eq(l: &Value, r: &Value) -> bool {
    match (l, r) {
        (Value::Null, Value::Undefined) | (Value::Undefined, Value::Null) => true,
        (Value::Number(_), Value::String(_))
        | (Value::String(_), Value::Number(_))
        | (Value::Boolean(_), _)
        | (_, Value::Boolean(_)) => l.to_number() == r.to_number(),
        _ => l == r,
    }
}

/// Evaluates JavaScript source using default safety limits.
pub fn eval(input: &str) -> Result<Value, JsError> {
    eval_with_limits(input, Limits::default())
}

/// Evaluates JavaScript source with explicit step and call-depth limits.
pub fn eval_with_limits(input: &str, limits: Limits) -> Result<Value, JsError> {
    let program = parse(input).map_err(JsError::Syntax)?;
    let global = Environment::new(None);
    let mut interpreter = Interpreter {
        limits,
        steps: 0,
        call_depth: 0,
    };
    match interpreter.exec_block(&program.statements, &global)? {
        ControlFlow::None(value) | ControlFlow::Return(value) => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_recursion_closures_and_strings() {
        let code = r#"
            function makeAdder(x) {
                function add(y) {
                    return x + y;
                }
                return add;
            }
            function fact(n) {
                if (n <= 1) { return 1; }
                return n * fact(n - 1);
            }
            const add5 = makeAdder(5);
            "result=" + (add5(7) + fact(5));
        "#;
        assert_eq!(eval(code), Ok(Value::String("result=132".to_owned())));
    }

    #[test]
    fn enforces_const_immutability_and_step_and_depth_limits() {
        assert!(matches!(eval("const x = 1; x = 2;"), Err(JsError::Type(_))));
        assert!(matches!(
            eval_with_limits(
                "while (true) {}",
                Limits {
                    max_steps: 200,
                    max_call_depth: 16
                }
            ),
            Err(JsError::LimitExceeded(_))
        ));
        assert!(matches!(
            eval_with_limits(
                "function boom() { return boom(); } boom();",
                Limits {
                    max_steps: 10_000,
                    max_call_depth: 16
                }
            ),
            Err(JsError::LimitExceeded(_))
        ));
    }
}
