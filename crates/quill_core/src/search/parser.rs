//! OR joins conjunctions. Within a conjunction, AND is optional between terms.
//! Parse runs of operators iteratively and only recurse for bounded groups.

use super::{Expression, Filter, Needs, Query, SyntaxError};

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
        });
    }
    let mut parser = Parser {
        tokens: tokens.into_iter().peekable(),
    };
    let root = parser.disjunction(0)?;
    if parser.tokens.next().is_some() {
        return Err(SyntaxError::Parenthesis);
    }
    Ok(Query { root, needs })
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
                    while let Some(c) =
                        chars.next_if(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '"'))
                    {
                        word.push(c);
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
