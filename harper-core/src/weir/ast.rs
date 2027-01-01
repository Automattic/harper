use harper_brill::UPOS;
use hashbrown::HashMap;
use is_macro::Is;
use itertools::Itertools;

use crate::expr::{Expr, Filter, LongestMatchOf, SequenceExpr, UnlessStep};
use crate::patterns::{AnyPattern, DerivedFrom, UPOSSet, WhitespacePattern, Word};
use crate::{CharString, CharStringExt, Lrc, Punctuation, Token};

use super::Error;

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Ast {
    pub stmts: Vec<AstStmtNode>,
}

impl Ast {
    /// Construct a new abstract syntax tree from individual statements.
    pub fn new(stmts: Vec<AstStmtNode>) -> Self {
        Self { stmts }
    }

    /// Get the value of a variable from the last time it was set.
    pub fn get_variable_value(&self, var_name: &str) -> Option<&'_ AstVariable> {
        for stmt in self.stmts.iter().rev() {
            if let AstStmtNode::DeclareVariable { name, value } = stmt
                && name == var_name
            {
                return Some(value);
            }
        }
        None
    }

    /// Get the value of an expression from the last time it was set.
    pub fn get_expr(&self, expr_name: &str) -> Option<&'_ AstExprNode> {
        for stmt in self.stmts.iter().rev() {
            if let AstStmtNode::SetExpr { name, value } = stmt
                && name == expr_name
            {
                return Some(value);
            }
        }
        None
    }

    /// Iterate through all unique variable values, from the last time they were set.
    pub fn iter_variable_values(&self) -> impl Iterator<Item = (&str, &AstVariable)> {
        self.stmts
            .iter()
            .rev()
            .filter_map(|n| match n {
                AstStmtNode::DeclareVariable { name, value } => Some((name.as_str(), value)),
                _ => None,
            })
            .unique_by(|(n, _)| *n)
    }

    /// Iterate through all the tests in the tree, starting with the one first declared in the
    /// tree.
    pub fn iter_tests(&self) -> impl Iterator<Item = (&str, &str)> {
        self.stmts.iter().filter_map(|stmt| match stmt {
            AstStmtNode::Test { expect, to_be } => Some((expect.as_str(), to_be.as_str())),
            AstStmtNode::Allows { value } => Some((value.as_str(), value.as_str())),
            _ => None,
        })
    }

    /// Iterate through all the expressions in the tree, starting with the one first declared in the
    /// tree.
    pub fn iter_exprs(&self) -> impl Iterator<Item = (&str, &AstExprNode)> {
        self.stmts.iter().filter_map(|stmt| {
            if let AstStmtNode::SetExpr { name, value } = stmt {
                Some((name.as_str(), value))
            } else {
                None
            }
        })
    }
}

/// A node that represents an expression that can be used to search through natural language.
#[derive(Debug, Clone, Is, Eq, PartialEq)]
pub enum AstExprNode {
    Whitespace,
    /// A progressive verb.
    Progressive,
    /// A numeric token, matched using [`crate::TokenKind::is_number`] rather than a UPOS tag.
    Number,
    UPOSSet(Vec<UPOS>),
    Word(CharString),
    DerivativeOf(CharString),
    Punctuation(Punctuation),
    Not(Box<AstExprNode>),
    NotAhead(Box<AstExprNode>),
    Seq(Vec<AstExprNode>),
    Arr(Vec<AstExprNode>),
    Filter(Vec<AstExprNode>),
    ExprRef(CharString),
    Anything,
}

impl AstExprNode {
    /// Create an actual expression that fulfills the pattern matching contract defined by this tree.
    ///
    /// Requires a map of all expressions currently in the context.
    pub fn to_expr(
        &self,
        ctx_exprs: &HashMap<String, Lrc<Box<dyn Expr>>>,
    ) -> Result<Box<dyn Expr>, Error> {
        match self {
            AstExprNode::Anything => Ok(Box::new(AnyPattern)),
            AstExprNode::Progressive => Ok(Box::new(|tok: &Token, _: &[char]| {
                tok.kind.is_verb_progressive_form()
            })),
            AstExprNode::Number => Ok(Box::new(|tok: &Token, _: &[char]| tok.kind.is_number())),
            AstExprNode::UPOSSet(upos) => Ok(Box::new(UPOSSet::new(upos))),
            AstExprNode::Whitespace => Ok(Box::new(WhitespacePattern)),
            AstExprNode::Word(word) => Ok(Box::new(Word::from_chars(word))),
            AstExprNode::DerivativeOf(word) => Ok(Box::new(DerivedFrom::new_from_chars(word))),
            AstExprNode::Not(ast_node) => Ok(Box::new(UnlessStep::new(
                ast_node.to_expr(ctx_exprs)?,
                |_tok: &Token, _: &[char]| true,
            )) as Box<dyn Expr>),
            AstExprNode::Seq(children) => {
                let mut expr = SequenceExpr::default();

                for node in children {
                    expr = expr.then_boxed(node.to_expr(ctx_exprs)?);
                }

                Ok(Box::new(expr))
            }
            AstExprNode::Arr(children) => {
                let mut expr = LongestMatchOf::default();

                for node in children {
                    expr.add_boxed(node.to_expr(ctx_exprs)?);
                }

                Ok(Box::new(expr))
            }
            AstExprNode::Filter(children) => {
                let steps: Vec<Box<dyn Expr>> = children
                    .iter()
                    .map(|n| n.to_expr(ctx_exprs))
                    .process_results(|iter| iter.collect())?;

                Ok(Box::new(Filter::new(steps)))
            }
            AstExprNode::Punctuation(punct) => {
                let punct = *punct;

                Ok(Box::new(move |tok: &Token, _: &[char]| {
                    tok.kind.as_punctuation().is_some_and(|p| *p == punct)
                }))
            }
            AstExprNode::ExprRef(name) => ctx_exprs
                .get(&name.to_string())
                .map(|e| Box::new(e.clone()) as Box<dyn Expr>)
                .ok_or_else(|| Error::UnableToResolveExpr(name.to_string())),
            AstExprNode::NotAhead(ast_node) => {
                Ok(Box::new(NegativeLookahead(ast_node.to_expr(ctx_exprs)?)) as Box<dyn Expr>)
            }
        }
    }
}

/// A variable defined by the `let` keyword.
#[derive(Debug, Clone, Is, Eq, PartialEq)]
pub enum AstVariable {
    String(String),
    Array(Vec<AstVariable>),
}

impl AstVariable {
    pub fn create_string(val: impl ToString) -> Self {
        Self::String(val.to_string())
    }
}

/// An AST node that represents a top-level statement.
#[derive(Debug, Clone, Is, Eq, PartialEq)]
pub enum AstStmtNode {
    DeclareVariable { name: String, value: AstVariable },
    SetExpr { name: String, value: AstExprNode },
    Comment(String),
    Test { expect: String, to_be: String },
    Allows { value: String },
}

impl AstStmtNode {
    pub fn create_declare_variable(name: impl ToString, value: AstVariable) -> Self {
        Self::DeclareVariable {
            name: name.to_string(),
            value,
        }
    }

    pub fn create_set_expr(name: impl ToString, value: AstExprNode) -> Self {
        Self::SetExpr {
            name: name.to_string(),
            value,
        }
    }

    pub fn create_test(expect: impl ToString, to_be: impl ToString) -> Self {
        Self::Test {
            expect: expect.to_string(),
            to_be: to_be.to_string(),
        }
    }

    pub fn create_allow_test(value: impl ToString) -> Self {
        Self::Allows {
            value: value.to_string(),
        }
    }
}

struct NegativeLookahead(Box<dyn Expr>);

impl Expr for NegativeLookahead {
    fn run(&self, cursor: usize, tokens: &[Token], source: &[char]) -> Option<crate::Span<Token>> {
        match self.0.run(cursor, tokens, source) {
            Some(_) => None,
            None => Some(crate::Span::new(cursor, cursor)),
        }
    }
}
