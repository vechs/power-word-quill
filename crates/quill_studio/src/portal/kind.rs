pub(super) fn single_line(kind: &str) -> bool {
    matches!(
        kind,
        "textinput"
            | "password"
            | "email"
            | "number"
            | "date"
            | "datetime-local"
            | "month"
            | "time"
            | "week"
            | "search"
            | "tel"
            | "url"
    )
}

pub(super) fn is_field(kind: &str) -> bool {
    single_line(kind)
        || matches!(
            kind,
            "textarea" | "file" | "checkbox" | "radio" | "select" | "range"
        )
}
