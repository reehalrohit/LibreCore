// SPDX-License-Identifier: GPL-3.0-only
//! Recursive-descent parser for the LibreJS foundation.

use crate::ast::{BinaryOp, BindingKind, Expr, Program, Stmt, UnaryOp};
use crate::lexer::{tokenize, Token};

const MAX_PARSE_DEPTH: usize = 128;

/// Parses JavaScript source code into an AST `Program`.
pub fn parse(input: &str) -> Result<Program, String> {
    let tokens = tokenize(input)?;
    let mut parser = Parser {
        tokens,
        cursor: 0,
        depth: 0,
    };
    let mut statements = Vec::new();
    while !matches!(parser.peek(), Token::Eof) {
        statements.push(parser.parse_stmt()?);
    }
    Ok(Program { statements })
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.cursor).unwrap_or(&Token::Eof)
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens.get(self.cursor).cloned().unwrap_or(Token::Eof);
        if self.cursor < self.tokens.len() {
            self.cursor += 1;
        }
        token
    }

    fn eat(&mut self, expected: &Token) -> bool {
        if self.peek() == expected {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &Token) -> Result<(), String> {
        if self.eat(expected) {
            Ok(())
        } else {
            Err(format!("expected {expected:?}, got {:?}", self.peek()))
        }
    }

    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            return Err("maximum parser nesting depth exceeded".to_owned());
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        self.enter()?;
        let result = match self.peek() {
            Token::Semicolon => {
                self.advance();
                Ok(Stmt::Empty)
            }
            Token::Let => self.parse_var_decl(BindingKind::Let),
            Token::Const => self.parse_var_decl(BindingKind::Const),
            Token::Var => self.parse_var_decl(BindingKind::Var),
            Token::Function => self.parse_function_decl(),
            Token::Return => {
                self.advance();
                if matches!(self.peek(), Token::Semicolon | Token::RBrace | Token::Eof) {
                    self.eat(&Token::Semicolon);
                    Ok(Stmt::Return(None))
                } else {
                    let expr = self.parse_expr()?;
                    self.eat(&Token::Semicolon);
                    Ok(Stmt::Return(Some(expr)))
                }
            }
            Token::If => {
                self.advance();
                self.expect(&Token::LParen)?;
                let condition = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                let then_branch = Box::new(self.parse_stmt()?);
                let else_branch = if self.eat(&Token::Else) {
                    Some(Box::new(self.parse_stmt()?))
                } else {
                    None
                };
                Ok(Stmt::If {
                    condition,
                    then_branch,
                    else_branch,
                })
            }
            Token::While => {
                self.advance();
                self.expect(&Token::LParen)?;
                let condition = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                let body = Box::new(self.parse_stmt()?);
                Ok(Stmt::While {
                    condition,
                    update: None,
                    body,
                })
            }
            Token::For => self.parse_for(),
            Token::Break => {
                self.advance();
                self.eat(&Token::Semicolon);
                Ok(Stmt::Break)
            }
            Token::Continue => {
                self.advance();
                self.eat(&Token::Semicolon);
                Ok(Stmt::Continue)
            }
            Token::LBrace => Ok(Stmt::Block(self.parse_block()?)),
            _ => {
                let expr = self.parse_expr()?;
                self.eat(&Token::Semicolon);
                Ok(Stmt::Expr(expr))
            }
        };
        self.leave();
        result
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(&Token::LBrace)?;
        let mut stmts = Vec::new();
        while !matches!(self.peek(), Token::RBrace | Token::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(&Token::RBrace)?;
        Ok(stmts)
    }

    fn parse_var_decl(&mut self, kind: BindingKind) -> Result<Stmt, String> {
        self.advance();
        let name = match self.advance() {
            Token::Ident(name) => name,
            other => return Err(format!("expected identifier in declaration, got {other:?}")),
        };
        let init = if self.eat(&Token::Eq) {
            Some(self.parse_expr()?)
        } else {
            None
        };
        self.eat(&Token::Semicolon);
        Ok(Stmt::VarDecl { kind, name, init })
    }

    fn parse_function_decl(&mut self) -> Result<Stmt, String> {
        self.advance();
        let name = match self.advance() {
            Token::Ident(name) => name,
            other => return Err(format!("expected function name, got {other:?}")),
        };
        self.expect(&Token::LParen)?;
        let mut params = Vec::new();
        while !matches!(self.peek(), Token::RParen | Token::Eof) {
            match self.advance() {
                Token::Ident(param) => params.push(param),
                other => return Err(format!("expected parameter name, got {other:?}")),
            }
            if !self.eat(&Token::Comma) {
                break;
            }
        }
        self.expect(&Token::RParen)?;
        let body = self.parse_block()?;
        Ok(Stmt::FunctionDecl { name, params, body })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        self.advance(); // 'for'
        self.expect(&Token::LParen)?;
        let init = match self.peek() {
            Token::Semicolon => {
                self.advance();
                None
            }
            Token::Let => Some(self.parse_var_decl(BindingKind::Let)?),
            Token::Const => Some(self.parse_var_decl(BindingKind::Const)?),
            Token::Var => Some(self.parse_var_decl(BindingKind::Var)?),
            _ => {
                let expr = self.parse_expr()?;
                self.expect(&Token::Semicolon)?;
                Some(Stmt::Expr(expr))
            }
        };
        let condition = if self.eat(&Token::Semicolon) {
            Expr::Bool(true)
        } else {
            let cond = self.parse_expr()?;
            self.expect(&Token::Semicolon)?;
            cond
        };
        let update = if self.eat(&Token::RParen) {
            None
        } else {
            let expr = self.parse_expr()?;
            self.expect(&Token::RParen)?;
            Some(Box::new(Stmt::Expr(expr)))
        };
        let body = Box::new(self.parse_stmt()?);
        let loop_stmt = Stmt::While {
            condition,
            update,
            body,
        };
        if let Some(init_stmt) = init {
            Ok(Stmt::Block(vec![init_stmt, loop_stmt]))
        } else {
            Ok(loop_stmt)
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.enter()?;
        let result = self.parse_assignment();
        self.leave();
        result
    }

    fn parse_assignment(&mut self) -> Result<Expr, String> {
        let expr = self.parse_logical_or()?;
        if self.eat(&Token::Eq) {
            let value = Box::new(self.parse_assignment()?);
            return match expr {
                Expr::Ident(name) => Ok(Expr::Assign { name, value }),
                Expr::Member { object, property } => Ok(Expr::MemberAssign {
                    object,
                    property,
                    value,
                }),
                Expr::Index { object, index } => Ok(Expr::IndexAssign {
                    object,
                    index,
                    value,
                }),
                _ => Err("invalid assignment target".to_owned()),
            };
        }
        Ok(expr)
    }

    fn parse_logical_or(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_logical_and()?;
        while self.eat(&Token::OrOr) {
            let right = self.parse_logical_and()?;
            expr = Expr::Binary {
                op: BinaryOp::Or,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_logical_and(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_equality()?;
        while self.eat(&Token::AndAnd) {
            let right = self.parse_equality()?;
            expr = Expr::Binary {
                op: BinaryOp::And,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_equality(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_comparison()?;
        loop {
            let op = match self.peek() {
                Token::EqEq => BinaryOp::Eq,
                Token::StrictEq => BinaryOp::StrictEq,
                Token::NotEq => BinaryOp::NotEq,
                Token::StrictNotEq => BinaryOp::StrictNotEq,
                _ => break,
            };
            self.advance();
            let right = self.parse_comparison()?;
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_comparison(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_additive()?;
        loop {
            let op = match self.peek() {
                Token::Lt => BinaryOp::Lt,
                Token::LtEq => BinaryOp::LtEq,
                Token::Gt => BinaryOp::Gt,
                Token::GtEq => BinaryOp::GtEq,
                _ => break,
            };
            self.advance();
            let right = self.parse_additive()?;
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_additive(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_multiplicative()?;
        loop {
            let op = match self.peek() {
                Token::Plus => BinaryOp::Add,
                Token::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            let right = self.parse_multiplicative()?;
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Token::Star => BinaryOp::Mul,
                Token::Slash => BinaryOp::Div,
                Token::Percent => BinaryOp::Rem,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            expr = Expr::Binary {
                op,
                left: Box::new(expr),
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Token::Minus => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Token::Bang => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Token::Typeof => {
                self.advance();
                Ok(Expr::Unary {
                    op: UnaryOp::Typeof,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_call(),
        }
    }

    fn parse_call(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.eat(&Token::LParen) {
                let mut args = Vec::new();
                while !matches!(self.peek(), Token::RParen | Token::Eof) {
                    args.push(self.parse_expr()?);
                    if !self.eat(&Token::Comma) {
                        break;
                    }
                }
                self.expect(&Token::RParen)?;
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                };
            } else if self.eat(&Token::Dot) {
                let property = match self.advance() {
                    Token::Ident(name) => name,
                    other => {
                        return Err(format!("expected property name after '.', got {other:?}"))
                    }
                };
                expr = Expr::Member {
                    object: Box::new(expr),
                    property,
                };
            } else if self.eat(&Token::LBracket) {
                let index = Box::new(self.parse_expr()?);
                self.expect(&Token::RBracket)?;
                expr = Expr::Index {
                    object: Box::new(expr),
                    index,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.advance() {
            Token::Undefined => Ok(Expr::Undefined),
            Token::Null => Ok(Expr::Null),
            Token::True => Ok(Expr::Bool(true)),
            Token::False => Ok(Expr::Bool(false)),
            Token::Number(n) => Ok(Expr::Number(n)),
            Token::String(s) => Ok(Expr::String(s)),
            Token::Ident(name) => Ok(Expr::Ident(name)),
            Token::LBracket => {
                let mut items = Vec::new();
                while !matches!(self.peek(), Token::RBracket | Token::Eof) {
                    items.push(self.parse_expr()?);
                    if !self.eat(&Token::Comma) {
                        break;
                    }
                }
                self.expect(&Token::RBracket)?;
                Ok(Expr::Array(items))
            }
            Token::LBrace => {
                let mut entries = Vec::new();
                while !matches!(self.peek(), Token::RBrace | Token::Eof) {
                    let key = match self.advance() {
                        Token::Ident(name) | Token::String(name) => name,
                        other => return Err(format!("expected object key, got {other:?}")),
                    };
                    self.expect(&Token::Colon)?;
                    let value = self.parse_expr()?;
                    entries.push((key, value));
                    if !self.eat(&Token::Comma) {
                        break;
                    }
                }
                self.expect(&Token::RBrace)?;
                Ok(Expr::Object(entries))
            }
            Token::LParen => {
                let expr = self.parse_expr()?;
                self.expect(&Token::RParen)?;
                Ok(expr)
            }
            other => Err(format!("unexpected token in expression: {other:?}")),
        }
    }
}
