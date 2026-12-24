//! Compile only predicates whose answers can safely narrow the Rust evaluator.
//! Apply NOT before dropping unsupported predicates. In particular, losing one
//! disjunct means no restriction, whereas losing one conjunct is still useful.
use super::{Comparison, Expression, Filter, Query};
use crate::references::Library;
use rusqlite::types::Value;

/// Parameterized candidate filter. The full expression still runs on every hit.
pub struct Plan {
    pub(crate) sql: String,
    pub(crate) bindings: Vec<Value>,
}

debug_summary!(Plan, "parameters" => bindings.len());

impl Query {
    /// Build a candidate filter, or return None if the complete scope is needed.
    /// Pass the desktop's reference library when citations participate in Find.
    pub fn index_plan(&self, references: Option<&Library>) -> Option<Plan> {
        compile(&self.root, references, false)
    }
}

fn compile(expr: &Expression, refs: Option<&Library>, negative: bool) -> Option<Plan> {
    match expr {
        Expression::Not(term) => compile(term, refs, !negative),
        Expression::All(terms) | Expression::Any(terms) => {
            let union = matches!(expr, Expression::Any(_)) != negative;
            let mut parts = Vec::new();
            let mut bindings = Vec::new();
            for term in terms {
                if let Some(plan) = compile(term, refs, negative) {
                    parts.push(plan.sql);
                    bindings.extend(plan.bindings);
                } else if union {
                    return None;
                }
            }
            (!parts.is_empty()).then(|| Plan {
                sql: format!("({})", parts.join(if union { " OR " } else { " AND " })),
                bindings,
            })
        }
        Expression::Test(filter) => {
            let mut bindings = Vec::new();
            let sql = match filter {
                Filter::Text(needle) => {
                    // Reference matches depend on the campaign library, not indexed dialogue.
                    if refs.is_some_and(|library| {
                        library.documents.iter().filter(|d| d.active).any(|doc| {
                            doc.title.to_lowercase().contains(needle)
                                || doc
                                    .sections
                                    .iter()
                                    .any(|s| s.heading.to_lowercase().contains(needle))
                        })
                    }) || needle.contains('\0')
                        || needle.chars().count() < 3
                    {
                        return None;
                    }
                    // A bound, quoted phrase is always literal, including FTS operators.
                    bindings.push(Value::Text(format!(
                        r#""{}""#,
                        needle.replace('"', r#""""#)
                    )));
                    "rowid IN (SELECT rowid FROM transcript_fts WHERE transcript_fts MATCH ?)"
                        .into()
                }
                Filter::Actor(name) | Filter::Speaker(name) | Filter::Tag(name) => {
                    let column = match filter {
                        Filter::Actor(_) => "actor_key",
                        Filter::Speaker(_) => "speaker_key",
                        _ => "tag",
                    };
                    bindings.push(Value::Text(name.clone()));
                    format!("{column} IS ?")
                }
                Filter::Microphone(mic) => {
                    let comparison = if *mic { "=" } else { "<>" };
                    format!("tag IS NOT NULL AND source {comparison} 'Microphone'")
                }
                Filter::Tagged => "tag IS NOT NULL AND tag NOT IN ('', 'unclassified')".into(),
                Filter::Confidence(op, limit) => {
                    let cmp = match op {
                        Comparison::Less => "<",
                        Comparison::AtMost => "<=",
                        Comparison::Equal => "=",
                        Comparison::AtLeast => ">=",
                        Comparison::Greater => ">",
                    };
                    bindings.push(Value::Real(f64::from(*limit)));
                    format!("confidence IS NOT NULL AND confidence {cmp} ?")
                }
                // A stale excerpt may be dropped by the Assistant. Only presence
                // is necessary, never exclude a row based on a stored mark.
                Filter::Highlight if !negative => "id IN (SELECT line_id FROM highlights)".into(),
                Filter::Colour(colour) if !negative => {
                    bindings.push(colour.map_or(Value::Null, |i| Value::Integer(i.into())));
                    "id IN (SELECT line_id FROM highlights WHERE colour IS ?)".into()
                }
                // Keep local dates, current casts, chapter anchors and versioned
                // review decisions in the canonical evaluator.
                _ => return None,
            };
            Some(Plan {
                sql: if negative {
                    format!("NOT ({sql})")
                } else {
                    sql
                },
                bindings,
            })
        }
    }
}
