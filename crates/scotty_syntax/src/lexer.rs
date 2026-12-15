use logos::Logos;

use crate::Span;

#[derive(Logos, Clone, Debug, PartialEq, Eq)]
#[logos(skip r"[ \t\r\n]+")]
#[logos(skip(r"//[^\n]*", allow_greedy = true))]
pub enum Token {
    #[token("use")]
    KwUse,
    #[token("type")]
    KwType,
    #[token("const")]
    KwConst,
    #[token("app")]
    KwApp,
    #[token("domain")]
    KwDomain,
    #[token("access")]
    KwAccess,
    #[token("topology")]
    KwTopology,
    #[token("model")]
    KwModel,
    #[token("mailbox")]
    KwMailbox,
    #[token("durable_object")]
    KwDurableObject,
    #[token("state")]
    KwState,
    #[token("auto")]
    KwAuto,
    #[token("timeout")]
    KwTimeout,
    #[token("decide")]
    KwDecide,
    #[token("after")]
    KwAfter,
    #[token("broadcast")]
    KwBroadcast,
    #[token("on")]
    KwOn,
    #[token("from")]
    KwFrom,
    #[token("as")]
    KwAs,
    #[token("route")]
    KwRoute,
    #[token("true")]
    KwTrue,
    #[token("false")]
    KwFalse,

    #[token("->")]
    Arrow,
    #[token("{")]
    LBrace,
    #[token("}")]
    RBrace,
    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("[")]
    LBracket,
    #[token("]")]
    RBracket,
    #[token("=")]
    Eq,
    #[token(":")]
    Colon,
    #[token(";")]
    Semi,
    #[token(",")]
    Comma,
    #[token(".")]
    Dot,

    #[regex(r#""([^"\\]|\\.)*""#, |lex| {
        let s = lex.slice();
        unescape(&s[1..s.len() - 1])
    })]
    Str(String),

    #[regex(r"[0-9]+(ms|s|m|h)", |lex| lex.slice().to_string())]
    Duration(String),

    #[regex(r"-?[0-9]+", |lex| lex.slice().parse::<i64>().ok())]
    Int(i64),

    #[regex(r"[A-Za-z_][A-Za-z0-9_]*", |lex| lex.slice().to_string())]
    Ident(String),
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpannedToken {
    pub token: Token,
    pub span: Span,
}

pub fn lex(src: &str) -> Result<Vec<SpannedToken>, crate::ParseError> {
    let mut out = Vec::new();
    let mut lexer = Token::lexer(src);
    while let Some(res) = lexer.next() {
        let r = lexer.span();
        let span = Span::new(r.start, r.end);
        match res {
            Ok(token) => out.push(SpannedToken { token, span }),
            Err(()) => {
                return Err(crate::ParseError {
                    message: format!("unexpected token `{}`", &src[r]),
                    span,
                });
            }
        }
    }
    Ok(out)
}
