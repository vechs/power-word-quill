//! OR joins conjunctions. Within a conjunction, AND is optional between terms.
//! Parse runs of operators iteratively and only recurse for bounded groups.

use super::{Expression, Filter, NameField, NameList, Needs, Query, SyntaxError};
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
            uses_lists: false,
        });
    }
    let uses_lists = tokens
        .iter()
        .any(|t| matches!(t, Token::Term(Filter::Member(..))));
    let mut parser = Parser {
        tokens: tokens.into_iter().peekable(),
    };
    let root = parser.disjunction(0)?;
    if parser.tokens.next().is_some() {
        return Err(SyntaxError::Parenthesis);
    }
    Ok(Query {
        root,
        needs,
        uses_lists,
    })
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
    chars: &mut Peekable<Chars<'a>>,
) -> Result<Option<(bool, Filter)>, SyntaxError> {
    let (field, suffix) = word.split_once(':').unwrap_or((word, ""));
    let field = match field {
        "speaker" => NameField::Speaker,
        "actor" => NameField::Actor,
        _ => return Ok(None),
    };
    if suffix == "*" {
        return Ok(Some((false, Filter::Assigned(field))));
    }
    if let Some(list) = suffix.strip_prefix('@').and_then(name_list) {
        return Ok(Some((false, Filter::Member(field, list))));
    }
    if !matches!(suffix, "" | "not" | "in") {
        return Ok(None);
    }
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
                    if matches!(word.as_str(), "actor:" | "speaker:") {
                        while chars.next_if(|c| c.is_whitespace()).is_some() {}
                        if matches!(chars.peek(), Some('@' | '*')) {
                            word = word_tail(&mut chars, word);
                        }
                    }
                }
                if ch == '"' || chars.next_if_eq(&'"').is_some() {
                    let literal = word.is_empty();
                    if !literal && !word.ends_with(':') {
                        return Err(SyntaxError::InvalidFilter);
                    }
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
                    if literal {
                        tokens.push(Token::Term(Filter::Text(word)));
                        continue;
                    }
                } else if let Some((negative, filter)) = membership(&word, &mut chars)? {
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
