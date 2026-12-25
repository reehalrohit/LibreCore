// SPDX-License-Identifier: GPL-3.0-only
//! Bounded tree-walking interpreter for the LibreJS foundation.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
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

/// Callback signature for host-provided functions exposed to LibreJS scripts.
pub type NativeCallback = dyn Fn(&[Value]) -> Result<Value, JsError>;

/// Host-provided callable function exposed to LibreJS scripts.
#[derive(Clone)]
pub struct NativeFn(pub Rc<NativeCallback>);

impl fmt::Debug for NativeFn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[NativeFunction]")
    }
}

/// Runtime value in LibreJS.
#[derive(Clone, Debug)]
pub enum Value {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    String(String),
    Object(Rc<RefCell<HashMap<String, Value>>>),
    Array(Rc<RefCell<Vec<Value>>>),
    Function {
        params: Vec<String>,
        body: Vec<Stmt>,
        env: EnvRef,
    },
    NativeFunction(NativeFn),
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Undefined, Self::Undefined) | (Self::Null, Self::Null) => true,
            (Self::Boolean(a), Self::Boolean(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => Rc::ptr_eq(a, b),
            (Self::Array(a), Self::Array(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Value {
    /// Creates a new empty JS object value.
    #[must_use]
    pub fn object() -> Self {
        Self::Object(Rc::new(RefCell::new(HashMap::new())))
    }

    /// Creates a new JS array value.
    #[must_use]
    pub fn array(items: Vec<Self>) -> Self {
        Self::Array(Rc::new(RefCell::new(items)))
    }

    /// Wraps a Rust closure as a callable `NativeFunction` value.
    #[must_use]
    pub fn native_fn<F>(func: F) -> Self
    where
        F: Fn(&[Self]) -> Result<Self, JsError> + 'static,
    {
        Self::NativeFunction(NativeFn(Rc::new(func)))
    }

    /// Returns the ECMAScript `typeof` string for this value.
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Undefined => "undefined",
            Self::Null | Self::Object(_) | Self::Array(_) => "object",
            Self::Boolean(_) => "boolean",
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Function { .. } | Self::NativeFunction(_) => "function",
        }
    }

    #[must_use]
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Boolean(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Object(_) | Self::Array(_) | Self::Function { .. } | Self::NativeFunction(_) => {
                true
            }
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
            Self::Object(_) | Self::Array(_) | Self::Function { .. } | Self::NativeFunction(_) => {
                f64::NAN
            }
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
            Self::Object(_) => "[object Object]".to_owned(),
            Self::Array(items) => items
                .borrow()
                .iter()
                .map(Self::to_js_string)
                .collect::<Vec<_>>()
                .join(","),
            Self::Function { .. } | Self::NativeFunction(_) => "[Function]".to_owned(),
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
    Break,
    Continue,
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
                flow @ (ControlFlow::Return(_) | ControlFlow::Break | ControlFlow::Continue) => {
                    return Ok(flow);
                }
            }
        }
        Ok(ControlFlow::None(last))
    }

    fn exec_stmt(&mut self, stmt: &Stmt, env: &EnvRef) -> Result<ControlFlow, JsError> {
        self.tick()?;
        match stmt {
            Stmt::Empty => Ok(ControlFlow::None(Value::Undefined)),
            Stmt::Break => Ok(ControlFlow::Break),
            Stmt::Continue => Ok(ControlFlow::Continue),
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
            Stmt::While {
                condition,
                update,
                body,
            } => {
                let mut last = Value::Undefined;
                while self.eval_expr(condition, env)?.is_truthy() {
                    self.tick()?;
                    match self.exec_stmt(body, env)? {
                        ControlFlow::None(value) => last = value,
                        ControlFlow::Break => break,
                        ControlFlow::Continue => {}
                        ret @ ControlFlow::Return(_) => return Ok(ret),
                    }
                    if let Some(update_stmt) = update {
                        if let ret @ ControlFlow::Return(_) = self.exec_stmt(update_stmt, env)? {
                            return Ok(ret);
                        }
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
            Expr::Object(entries) => {
                let mut map = HashMap::with_capacity(entries.len());
                for (key, value_expr) in entries {
                    map.insert(key.clone(), self.eval_expr(value_expr, env)?);
                }
                Ok(Value::Object(Rc::new(RefCell::new(map))))
            }
            Expr::Array(items) => {
                let mut values = Vec::with_capacity(items.len());
                for item in items {
                    values.push(self.eval_expr(item, env)?);
                }
                Ok(Value::Array(Rc::new(RefCell::new(values))))
            }
            Expr::Member { object, property } => {
                let target = self.eval_expr(object, env)?;
                get_property(&target, property)
            }
            Expr::Index { object, index } => {
                let target = self.eval_expr(object, env)?;
                let key = self.eval_expr(index, env)?;
                match target {
                    Value::Array(items) => {
                        let i = key.to_number();
                        if i.is_finite() && i >= 0.0 && i.fract() == 0.0 {
                            Ok(items
                                .borrow()
                                .get(i as usize)
                                .cloned()
                                .unwrap_or(Value::Undefined))
                        } else {
                            Ok(Value::Undefined)
                        }
                    }
                    Value::Object(map) => Ok(map
                        .borrow()
                        .get(&key.to_js_string())
                        .cloned()
                        .unwrap_or(Value::Undefined)),
                    _ => Err(JsError::Type("cannot index non-object value".to_owned())),
                }
            }
            Expr::MemberAssign {
                object,
                property,
                value,
            } => {
                let target = self.eval_expr(object, env)?;
                let assigned = self.eval_expr(value, env)?;
                match target {
                    Value::Object(map) => {
                        map.borrow_mut().insert(property.clone(), assigned.clone());
                        Ok(assigned)
                    }
                    _ => Err(JsError::Type(
                        "cannot set property on non-object value".to_owned(),
                    )),
                }
            }
            Expr::IndexAssign {
                object,
                index,
                value,
            } => {
                let target = self.eval_expr(object, env)?;
                let key = self.eval_expr(index, env)?;
                let assigned = self.eval_expr(value, env)?;
                match target {
                    Value::Array(items) => {
                        let i = key.to_number();
                        if !i.is_finite() || i < 0.0 || i.fract() != 0.0 {
                            return Err(JsError::Type("invalid array index".to_owned()));
                        }
                        let idx = i as usize;
                        if idx > 10_000 {
                            return Err(JsError::LimitExceeded("array index limit exceeded"));
                        }
                        let mut vec = items.borrow_mut();
                        if idx >= vec.len() {
                            vec.resize(idx + 1, Value::Undefined);
                        }
                        vec[idx] = assigned.clone();
                        Ok(assigned)
                    }
                    Value::Object(map) => {
                        map.borrow_mut()
                            .insert(key.to_js_string(), assigned.clone());
                        Ok(assigned)
                    }
                    _ => Err(JsError::Type(
                        "cannot assign index on non-object value".to_owned(),
                    )),
                }
            }
            Expr::Unary { op, expr } => {
                let value = self.eval_expr(expr, env)?;
                match op {
                    UnaryOp::Neg => Ok(Value::Number(-value.to_number())),
                    UnaryOp::Not => Ok(Value::Boolean(!value.is_truthy())),
                    UnaryOp::Typeof => Ok(Value::String(value.type_name().to_owned())),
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
        match func {
            Value::Function { params, body, env } => {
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
                    ControlFlow::Return(value) => value,
                    ControlFlow::None(_) | ControlFlow::Break | ControlFlow::Continue => {
                        Value::Undefined
                    }
                })
            }
            Value::NativeFunction(native) => {
                self.call_depth += 1;
                if self.call_depth > self.limits.max_call_depth {
                    return Err(JsError::LimitExceeded("maximum call stack depth exceeded"));
                }
                let out = (native.0)(&args);
                self.call_depth -= 1;
                out
            }
            _ => Err(JsError::Type("value is not callable".to_owned())),
        }
    }
}

fn get_property(target: &Value, property: &str) -> Result<Value, JsError> {
    match target {
        Value::Object(map) => Ok(map
            .borrow()
            .get(property)
            .cloned()
            .unwrap_or(Value::Undefined)),
        Value::Array(items) => match property {
            "length" => Ok(Value::Number(items.borrow().len() as f64)),
            "push" => {
                let items_ref = Rc::clone(items);
                Ok(Value::native_fn(move |args| {
                    let mut vec = items_ref.borrow_mut();
                    for arg in args {
                        vec.push(arg.clone());
                    }
                    Ok(Value::Number(vec.len() as f64))
                }))
            }
            "pop" => {
                let items_ref = Rc::clone(items);
                Ok(Value::native_fn(move |_| {
                    Ok(items_ref.borrow_mut().pop().unwrap_or(Value::Undefined))
                }))
            }
            "join" => {
                let items_ref = Rc::clone(items);
                Ok(Value::native_fn(move |args| {
                    let sep = args
                        .first()
                        .map_or_else(|| ",".to_owned(), Value::to_js_string);
                    let joined = items_ref
                        .borrow()
                        .iter()
                        .map(Value::to_js_string)
                        .collect::<Vec<_>>()
                        .join(&sep);
                    Ok(Value::String(joined))
                }))
            }
            _ => Ok(Value::Undefined),
        },
        Value::String(s) => match property {
            "length" => Ok(Value::Number(s.chars().count() as f64)),
            "toUpperCase" => {
                let owned = s.clone();
                Ok(Value::native_fn(move |_| {
                    Ok(Value::String(owned.to_uppercase()))
                }))
            }
            "toLowerCase" => {
                let owned = s.clone();
                Ok(Value::native_fn(move |_| {
                    Ok(Value::String(owned.to_lowercase()))
                }))
            }
            "trim" => {
                let owned = s.clone();
                Ok(Value::native_fn(move |_| {
                    Ok(Value::String(owned.trim().to_owned()))
                }))
            }
            _ => Ok(Value::Undefined),
        },
        Value::Undefined | Value::Null => Err(JsError::Type(format!(
            "cannot read property '{property}' of {}",
            target.to_js_string()
        ))),
        _ => Ok(Value::Undefined),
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
    eval_with_globals(input, Vec::new(), limits)
}

/// Evaluates JavaScript source with host-injected globals and explicit safety limits.
pub fn eval_with_globals(
    input: &str,
    globals: Vec<(String, Value)>,
    limits: Limits,
) -> Result<Value, JsError> {
    let program = parse(input).map_err(JsError::Syntax)?;
    let global = Environment::new(None);
    for (name, value) in globals {
        Environment::define(&global, name, value, false);
    }
    let mut interpreter = Interpreter {
        limits,
        steps: 0,
        call_depth: 0,
    };
    match interpreter.exec_block(&program.statements, &global)? {
        ControlFlow::None(value) | ControlFlow::Return(value) => Ok(value),
        ControlFlow::Break | ControlFlow::Continue => Ok(Value::Undefined),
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
    fn evaluates_objects_arrays_for_loops_and_native_functions() {
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let log_clone = Rc::clone(&log);
        let record = Value::native_fn(move |args| {
            let msg = args.first().map_or(String::new(), Value::to_js_string);
            log_clone.borrow_mut().push(msg);
            Ok(Value::Undefined)
        });
        let code = r#"
            const items = [1, 2];
            items.push(3);
            let sum = 0;
            for (let i = 0; i < items.length; i = i + 1) {
                sum = sum + items[i];
            }
            const obj = { label: "sum", value: sum };
            obj.value = obj.value + 4;
            record(obj.label + "=" + obj.value);
            obj.value;
        "#;
        let result =
            eval_with_globals(code, vec![("record".to_owned(), record)], Limits::default());
        assert_eq!(result, Ok(Value::Number(10.0)));
        assert_eq!(log.borrow().as_slice(), &["sum=10".to_owned()]);
    }

    #[test]
    fn handles_break_continue_typeof_and_collection_methods() {
        let code = r#"
            const out = [];
            for (let i = 0; i < 6; i = i + 1) {
                if (i == 2) { continue; }
                if (i == 5) { break; }
                out.push(i);
            }
            const popped = out.pop();
            const label = "  hi  ".trim().toUpperCase();
            label + ":" + popped + ":" + out.join("-") + ":" + (typeof popped) + ":" + (typeof null);
        "#;
        assert_eq!(
            eval(code),
            Ok(Value::String("HI:4:0-1-3:number:object".to_owned()))
        );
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
