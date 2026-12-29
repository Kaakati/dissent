//! The words under the message list: who is typing (`lib/typing-words.ts`). Names come oldest first; a name is its own
//! part so the row can set it in bold.

/// A run of the typing row: plain words, or a name the row sets in bold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Name(String),
}

/// "Ada is typing…", "Ada and Bo are typing…", up to four names, then three names and a count.
pub fn typing_parts(names: &[String]) -> Vec<Part> {
    let name = |i: usize| Part::Name(names[i].clone());
    let t = |s: &str| Part::Text(s.to_string());
    match names.len() {
        0 => Vec::new(),
        1 => vec![name(0), t(" is typing…")],
        2 => vec![name(0), t(" and "), name(1), t(" are typing…")],
        3 => vec![name(0), t(", "), name(1), t(" and "), name(2), t(" are typing…")],
        4 => vec![name(0), t(", "), name(1), t(", "), name(2), t(" and "), name(3), t(" are typing…")],
        n => vec![name(0), t(", "), name(1), t(", "), name(2), Part::Text(format!(" and {} more are typing…", n - 3))],
    }
}

/// The whole line as plain text, for a screen reader label or a test.
pub fn typing_text(names: &[String]) -> String {
    typing_parts(names)
        .into_iter()
        .map(|p| match p {
            Part::Text(t) | Part::Name(t) => t,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_then_a_count() {
        let names: Vec<String> = ["Ada", "Bo", "Cy", "Di", "Ed"].iter().map(|s| s.to_string()).collect();
        let text = |n: usize| typing_text(&names[..n]);
        assert_eq!(text(0), "");
        assert_eq!(text(1), "Ada is typing…");
        assert_eq!(text(2), "Ada and Bo are typing…");
        assert_eq!(text(3), "Ada, Bo and Cy are typing…");
        assert_eq!(text(4), "Ada, Bo, Cy and Di are typing…");
        assert_eq!(text(5), "Ada, Bo, Cy and 2 more are typing…");
        assert_eq!(typing_parts(&names[..2])[0], Part::Name("Ada".into()), "names are their own parts, for bold");
    }
}
