//! Finds long passages an agent took over word for word from another agent. Models in one chat imitate
//! each other; a copied paragraph looks like agreement but is only an echo.

/// Fewer words than this in a row can be a saying, a title or a definition.
pub const MIN_WORDS: usize = 20;

/// The words of a text, lower case, with where each begins.
fn words(text: &str) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = vec![];
    let mut inside = false;
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() {
            if !inside {
                out.push((String::new(), i));
            }
            if let Some(w) = out.last_mut() {
                w.0.extend(c.to_lowercase());
            }
            inside = true;
        } else if !matches!(c, '\'' | '’') {
            inside = false;
        }
    }
    out
}

fn joined(w: &[(String, usize)]) -> String {
    format!(" {} ", w.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" "))
}

#[derive(Debug, PartialEq)]
pub struct Copied {
    /// Which of the sources it was taken from.
    pub source: usize,
    pub words: usize,
    /// How the passage begins, as written in the reply.
    pub start: String,
}

/// The longest passage `reply` shares with one of `sources`. Passages that stand in quotation marks,
/// or that also occur in `given` (what the person wrote, files), are no echo of another agent.
pub fn find(reply: &str, sources: &[String], given: &[String]) -> Option<Copied> {
    let mine = words(reply);
    let given: Vec<String> = given.iter().map(|g| joined(&words(g))).collect();
    let mut best: Option<Copied> = None;
    for (source, text) in sources.iter().enumerate() {
        let theirs = words(text);
        // run[j] = how many words up to mine[i-1] and theirs[j-1] are the same.
        let mut run = vec![0usize; theirs.len() + 1];
        for (i, (word, _)) in mine.iter().enumerate() {
            for j in (1..=theirs.len()).rev() {
                run[j] = if &theirs[j - 1].0 == word { run[j - 1] + 1 } else { 0 };
                let n = run[j];
                let ends = i + 1 == mine.len() || j == theirs.len() || mine[i + 1].0 != theirs[j].0;
                if n < MIN_WORDS || !ends || best.as_ref().is_some_and(|b| b.words >= n) {
                    continue;
                }
                let passage = &mine[i + 1 - n..=i];
                let before = reply[..passage[0].1].trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '_' | '@'));
                let text = joined(passage);
                if before.ends_with(['"', '“', '„', '«', '>']) || given.iter().any(|g| g.contains(&text)) {
                    continue;
                }
                let end = mine.get(i + 2 - n + 11).map_or(reply.len(), |w| w.1);
                best = Some(Copied { source, words: n, start: reply[passage[0].1..end].trim_end().to_string() });
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSAGE: &str = "the Id wears the tailored suit of Superego righteousness, and it's the suit that everyone in the room ends up arguing with instead of him";

    fn found(reply: &str, sources: &[&str], given: &[&str]) -> Option<(usize, usize)> {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        find(reply, &v(sources), &v(given)).map(|c| (c.source, c.words))
    }

    #[test]
    fn a_copied_paragraph_is_found_whatever_its_punctuation() {
        let reply = format!("@Agent-Z **{}**! Now my own point.", PASSAGE.to_uppercase().replace(',', " —"));
        assert_eq!(found(&reply, &["something else", &format!("Well: {PASSAGE}. So.")], &[]), Some((1, 25)));
        let c = find(PASSAGE, &[PASSAGE.into()], &[]).unwrap();
        assert_eq!(c.start, "the Id wears the tailored suit of Superego righteousness, and it's the");
    }

    #[test]
    fn short_overlaps_quotes_and_shared_sources_are_no_echo() {
        let nineteen = PASSAGE.split(' ').take(19).collect::<Vec<_>>().join(" ");
        assert_eq!(found(&format!("{nineteen} something of my own"), &[PASSAGE], &[]), None);
        let twenty = PASSAGE.split(' ').take(20).collect::<Vec<_>>().join(" ");
        assert_eq!(found(&format!("{twenty} something of my own"), &[PASSAGE], &[]), Some((0, 20)));
        assert_eq!(found(&format!("Agent-X said: “{PASSAGE}”, and I disagree."), &[PASSAGE], &[]), None);
        assert_eq!(found(PASSAGE, &[PASSAGE], &[&format!("My paper says {PASSAGE}.")]), None);
        assert_eq!(found("", &["", PASSAGE], &[]), None);
    }
}
