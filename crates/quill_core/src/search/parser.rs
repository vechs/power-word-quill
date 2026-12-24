//! OR joins conjunctions. Within a conjunction, AND is optional between terms.
//! Parse runs of operators iteratively and only recurse for bounded groups.

use super::KEYWORDS;
use super::{Expression, Filter, NameField, NameList, Needs, Query, SyntaxError, Usage};
use std::{iter::Peekable, str::Chars};

const MAX_DEPTH: usize = 48;

enum Token {
    Term(Filter),
    Open,
    Close,
    And,
    Or,
    Not,
}

pub(super) fn compile(input: &str) -> Result<Query, SyntaxError> {
    let input = input.trim().to_lowercase();
    if input.is_empty() {
        return Ok(Query::default());
    }
    let mut needs = Needs::default();
    let tokens = tokenize(&input, &mut needs)?;
    // Keep the historic substring behaviour for plain multiword Find.
    if !input.contains('"')
        && tokens.len() > 1
        && tokens
            .iter()
            .all(|t| matches!(t, Token::Term(Filter::Text(_))))
    {
        return Ok(Query {
            root: Expression::Test(Filter::Text(input)),
            needs,
            usage: Usage::default(),
        });
    }
    let mut usage = Usage::default();
    for token in &tokens {
        match token {
            Token::Term(Filter::Member(..)) => usage.lists = true,
            Token::Term(Filter::Flagged) => usage.flags = true,
            Token::Term(Filter::Reference(_)) => usage.references = true,
            Token::Term(Filter::Session(_)) => usage.sessions = true,
            _ => {}
        }
    }
    let mut parser = Parser {
        tokens: tokens.into_iter().peekable(),
    };
    let root = parser.disjunction(0)?;
    if parser.tokens.next().is_some() {
        return Err(SyntaxError::Parenthesis);
    }
    Ok(Query { root, needs, usage })
}

fn word_tail(chars: &mut Peekable<Chars<'_>>, mut word: String) -> String {
    while let Some(c) = chars.next_if(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '"')) {
        word.push(c);
    }
    word
}

fn name_list(word: &str) -> Option<NameList> {
    match word {
        "speakers" => Some(NameList::Speakers),
        "roster" => Some(NameList::Roster),
        "actors" => Some(NameList::Actors),
        _ => None,
    }
}

// Only unquoted values are special. Quoting lets a user find literal names like
// "@roster". Keep existing IN / NOT IN queries, including saved searches.
fn membership<'a>(
    word: &str,
    legacy: Option<&mut Peekable<Chars<'a>>>,
) -> Result<Option<(bool, Filter)>, SyntaxError> {
    let (field, suffix) = word.split_once(':').unwrap_or((word, ""));
    let field = match field {
        "speaker" => NameField::Speaker,
        "actor" => NameField::Actor,
        _ => return Ok(None),
    };
    if word == "speaker:@gm" {
        return Ok(Some((false, Filter::Member(field, NameList::Gm))));
    }
    if suffix == "*" {
        return Ok(Some((false, Filter::Assigned(field))));
    }
    if let Some(list) = suffix.strip_prefix('@').and_then(name_list) {
        return Ok(Some((false, Filter::Member(field, list))));
    }
    if !matches!(suffix, "" | "not" | "in") {
        return Ok(None);
    }
    let Some(chars) = legacy else { return Ok(None) };
    let mut rest = chars.clone();
    let mut next = || {
        while rest.next_if(|c| c.is_whitespace()).is_some() {}
        word_tail(&mut rest, String::new())
    };
    let op = if suffix.is_empty() {
        next()
    } else {
        suffix.to_owned()
    };
    let negative = op == "not";
    if !(op == "in" || (negative && next() == "in")) {
        return Ok(None);
    }
    let list = match name_list(&next()) {
        Some(list) => list,
        None if suffix == "in" => return Ok(None),
        None => return Err(SyntaxError::InvalidFilter),
    };
    if rest.peek() == Some(&'"') {
        return Err(SyntaxError::InvalidFilter);
    }
    *chars = rest;
    Ok(Some((negative, Filter::Member(field, list))))
}

fn read_quoted(chars: &mut Peekable<Chars<'_>>, word: &mut String) -> Result<(), SyntaxError> {
    let start = word.len();
    loop {
        match chars.next().ok_or(SyntaxError::Quote)? {
            '"' => break,
            '\\' if matches!(chars.peek(), Some('"' | '\\')) => {
                word.push(chars.next().ok_or(SyntaxError::Quote)?);
            }
            c => word.push(c),
        }
    }
    if word[start..].trim().is_empty() {
        return Err(SyntaxError::MissingTerm);
    }
    if chars
        .peek()
        .is_some_and(|c| !c.is_whitespace() && !matches!(c, '(' | ')'))
    {
        return Err(SyntaxError::InvalidFilter);
    }
    Ok(())
}

// Expand field:(a b "two words") into (field:a OR field:b OR field:"two words").
// Build tokens directly so escaped names stay literal, and all normal validation,
// metadata tracking, boolean precedence and SQL planning remain shared.
fn value_group(
    field: &str,
    chars: &mut Peekable<Chars<'_>>,
    needs: &mut Needs,
    tokens: &mut Vec<Token>,
) -> Result<(), SyntaxError> {
    tokens.push(Token::Open);
    let mut after_value = false;
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        match chars.peek() {
            Some(')') => {
                chars.next();
                tokens.push(Token::Close);
                return Ok(());
            }
            Some('(') => return Err(SyntaxError::InvalidFilter),
            None => return Err(SyntaxError::Parenthesis),
            _ => {}
        }
        let mut word = format!("{field}:");
        let filter = if chars.next_if_eq(&'"').is_some() {
            read_quoted(chars, &mut word)?;
            Filter::parse(&word, needs)
        } else {
            let value = word_tail(chars, String::new());
            if matches!(value.as_str(), "or" | "and") {
                tokens.push(if value == "or" { Token::Or } else { Token::And });
                after_value = false;
                continue;
            }
            if value.contains(':') || chars.peek() == Some(&'"') {
                return Err(SyntaxError::InvalidFilter);
            }
            word.push_str(&value);
            // No look-ahead into subsequent values for the legacy IN syntax.
            match membership(&word, None)? {
                Some((_, filter)) => Some(filter),
                None => Filter::parse(&word, needs),
            }
        };
        if after_value {
            tokens.push(Token::Or);
        }
        tokens.push(Token::Term(filter.ok_or(SyntaxError::InvalidFilter)?));
        after_value = true;
    }
}

fn tokenize(input: &str, needs: &mut Needs) -> Result<Vec<Token>, SyntaxError> {
    let mut chars = input.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(ch) = chars.next() {
        let token = match ch {
            ch if ch.is_whitespace() => continue,
            '(' => Token::Open,
            ')' => Token::Close,
            '-' => Token::Not,
            _ => {
                let mut word = String::new();
                if ch != '"' {
                    word.push(ch);
                    word = word_tail(&mut chars, word);
                    if let Some(field) = word
                        .strip_suffix(':')
                        .filter(|f| KEYWORDS.contains(f) || *f == "color")
                    {
                        while chars.next_if(|c| c.is_whitespace()).is_some() {}
                        if chars.next_if_eq(&'(').is_some() {
                            value_group(field, &mut chars, needs, &mut tokens)?;
                            continue;
                        }
                        if matches!(field, "actor" | "speaker")
                            && matches!(chars.peek(), Some('@' | '*'))
                        {
                            word = word_tail(&mut chars, word);
                        }
                    }
                }
                if ch == '"' || chars.next_if_eq(&'"').is_some() {
                    let literal = word.is_empty();
                    if !literal && !word.ends_with(':') {
                        return Err(SyntaxError::InvalidFilter);
                    }
                    read_quoted(&mut chars, &mut word)?;
                    if literal {
                        tokens.push(Token::Term(Filter::Text(word)));
                        continue;
                    }
                } else if let Some((negative, filter)) = membership(&word, Some(&mut chars))? {
                    if negative {
                        tokens.push(Token::Not);
                    }
                    tokens.push(Token::Term(filter));
                    continue;
                }
                match word.as_str() {
                    "and" => Token::And,
                    "or" => Token::Or,
                    "not" => Token::Not,
                    _ => {
                        Token::Term(Filter::parse(&word, needs).ok_or(SyntaxError::InvalidFilter)?)
                    }
                }
            }
        };
        tokens.push(token);
    }
    Ok(tokens)
}

struct Parser {
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
}

impl Parser {
    fn disjunction(&mut self, depth: usize) -> Result<Expression, SyntaxError> {
        let first = self.conjunction(depth)?;
        if !matches!(self.tokens.peek(), Some(Token::Or)) {
            return Ok(first);
        }
        let mut branches = vec![first];
        while self.tokens.next_if(|t| matches!(t, Token::Or)).is_some() {
            branches.push(self.conjunction(depth)?);
        }
        Ok(Expression::Any(branches))
    }

    fn conjunction(&mut self, depth: usize) -> Result<Expression, SyntaxError> {
        let first = self.unary(depth)?;
        if matches!(self.tokens.peek(), None | Some(Token::Close | Token::Or)) {
            return Ok(first);
        }
        let mut terms = vec![first];
        while !matches!(self.tokens.peek(), None | Some(Token::Close | Token::Or)) {
            self.tokens.next_if(|t| matches!(t, Token::And));
            terms.push(self.unary(depth)?);
        }
        // Check cheap filters before free text, which can involve reference matching.
        terms.sort_by_key(|term| match term {
            Expression::Not(inner) => matches!(**inner, Expression::Test(Filter::Text(_))),
            _ => matches!(term, Expression::Test(Filter::Text(_))),
        });
        Ok(Expression::All(terms))
    }

    fn unary(&mut self, depth: usize) -> Result<Expression, SyntaxError> {
        let mut negate = false;
        while self.tokens.next_if(|t| matches!(t, Token::Not)).is_some() {
            negate = !negate;
        }
        let term = match self.tokens.next() {
            Some(Token::Term(filter)) => Expression::Test(filter),
            Some(Token::Open) => {
                if depth >= MAX_DEPTH {
                    return Err(SyntaxError::NestingLimit);
                }
                let group = self.disjunction(depth + 1)?;
                if !matches!(self.tokens.next(), Some(Token::Close)) {
                    return Err(SyntaxError::Parenthesis);
                }
                group
            }
            Some(Token::Close) if depth == 0 => return Err(SyntaxError::Parenthesis),
            _ => return Err(SyntaxError::MissingTerm),
        };
        Ok(if negate {
            Expression::Not(Box::new(term))
        } else {
            term
        })
    }
}
