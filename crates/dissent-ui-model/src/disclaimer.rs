//! The disclaimer (`DISCLAIMER.md` at the repository root) as the app shows it (`lib/disclaimer.ts`): its "Last
//! updated" date, which is what the user accepts, and its headings and paragraphs. The file uses no other markdown.

/// The notice's title, as the dialog and Settings › About name it.
pub const TITLE: &str = "Disclaimer and Limitation of Liability";

/// One block of the notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(String),
    Paragraph(String),
}

/// The date on the notice's `Last updated:` line, or an empty string when the line is missing.
pub fn updated(text: &str) -> String {
    text.lines().find_map(|l| l.strip_prefix("Last updated:")).map(|d| d.trim().to_string()).unwrap_or_default()
}

/// The notice's headings and paragraphs, in order, without the title and the date (the dialog shows those itself).
pub fn blocks(text: &str) -> Vec<Block> {
    let text = text.replace("\r\n", "\n");
    let mut out = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let flush = |lines: &mut Vec<&str>, out: &mut Vec<Block>| {
        let block = lines.join("\n");
        lines.clear();
        let block = block.trim();
        if block.is_empty() || block.starts_with("Last updated:") {
            return;
        }
        if let Some(h) = block.strip_prefix("## ") {
            out.push(Block::Heading(h.to_string()));
        } else if block.starts_with("# ") {
            // The title.
        } else {
            out.push(Block::Paragraph(block.replace('\n', " ")));
        }
    };
    for line in text.split('\n') {
        if line.trim().is_empty() {
            flush(&mut current, &mut out);
        } else {
            current.push(line);
        }
    }
    flush(&mut current, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Disclaimer and Limitation of Liability\r\n\r\nLast updated: October 29, 2026\r\n\r\nThis notice\r\napplies.\r\n\r\n\r\n## 1. What Dissent is\r\n\r\n1.1. Free.\r\n";

    #[test]
    fn the_date_and_blocks_are_read_without_the_title() {
        assert_eq!(updated(SAMPLE), "October 29, 2026");
        assert_eq!(
            blocks(SAMPLE),
            vec![Block::Paragraph("This notice applies.".into()), Block::Heading("1. What Dissent is".into()), Block::Paragraph("1.1. Free.".into())]
        );
        assert_eq!(updated("no date"), "");
    }

    #[test]
    fn the_shipped_notice_has_a_date_and_sections() {
        let text = include_str!("../../../DISCLAIMER.md");
        assert!(!updated(text).is_empty());
        assert!(blocks(text).iter().any(|b| matches!(b, Block::Heading(_))));
    }
}
