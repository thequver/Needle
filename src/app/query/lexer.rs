#[derive(Debug, Clone, PartialEq)]
pub(super) struct Word {
    pub text: String,
    // Byte-indexed provenance: quoted characters are literals, including wildcards.
    pub literal: Vec<bool>,
}
impl Word {
    pub fn tail(&self, start: usize) -> Self {
        Self {
            text: self.text[start..].into(),
            literal: self.literal[start..].to_vec(),
        }
    }
    pub fn split_list(&self) -> Vec<Self> {
        let mut start = 0;
        let mut out = Vec::new();
        for (i, c) in self.text.char_indices() {
            if c == ';' && !self.literal[i] {
                out.push(Self {
                    text: self.text[start..i].into(),
                    literal: self.literal[start..i].to_vec(),
                });
                start = i + 1;
            }
        }
        out.push(self.tail(start));
        out
    }
}
#[derive(Debug, PartialEq)]
pub(super) enum Token {
    Word(Word),
    L(char),
    R(char),
    Or,
    Not,
}
pub(super) fn normalized(s: &str) -> String {
    s.to_ascii_lowercase().replace('-', "")
}
pub(super) fn lex(input: &str) -> Result<Vec<Token>, String> {
    let mut out = Vec::new();
    let mut word = Word {
        text: String::new(),
        literal: Vec::new(),
    };
    let mut quoted = false;
    let mut started = false;
    let flush = |out: &mut Vec<Token>, word: &mut Word, started: &mut bool| {
        if *started {
            out.push(Token::Word(Word {
                text: std::mem::take(&mut word.text),
                literal: std::mem::take(&mut word.literal),
            }));
            *started = false;
        }
    };
    for (index, c) in input.char_indices() {
        let mut numeric_prefix = if !quoted && matches!(c, '<' | '>' | '!') {
            word.text.rsplit_once(':').is_some_and(|(p, v)| {
                matches!(
                    normalized(p.rsplit(':').next().unwrap_or("")).as_str(),
                    "size"
                        | "dm"
                        | "datemodified"
                        | "dc"
                        | "datecreated"
                        | "da"
                        | "dateaccessed"
                        | "len"
                        | "attributes"
                        | "attrib"
                ) && (v.is_empty() || v == "!")
            })
        } else {
            false
        };
        if numeric_prefix && c == '<' && !input[index + 1..].starts_with('=') {
            let mut in_quote = false;
            for (next, ch) in input[index + 1..].char_indices() {
                if ch == '"' {
                    in_quote = !in_quote;
                }
                if ch == '>' && !in_quote {
                    let tail = &input[index + next + 2..];
                    if tail
                        .chars()
                        .next()
                        .is_none_or(|c| c.is_whitespace() || matches!(c, '|' | '>' | ')'))
                    {
                        numeric_prefix = false;
                        break;
                    }
                }
            }
        }
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '<' | '>' | '!' if numeric_prefix => {
                word.text.push(c);
                word.literal.push(false);
                started = true;
            }
            '(' | ')' | '<' | '>' | '|' | '!' if !quoted => {
                flush(&mut out, &mut word, &mut started);
                out.push(match c {
                    '(' | '<' => Token::L(c),
                    ')' | '>' => Token::R(c),
                    '|' => Token::Or,
                    _ => Token::Not,
                });
            }
            c if c.is_whitespace() && !quoted => flush(&mut out, &mut word, &mut started),
            ':' if !quoted
                && word.text.ends_with('*')
                && !word.literal.last().copied().unwrap_or(false)
                && super::known_prefix(
                    word.text
                        .rsplit(':')
                        .next()
                        .unwrap_or("")
                        .trim_end_matches('*'),
                ) =>
            {
                word.text.pop();
                word.literal.pop();
                word.text.push(':');
                word.literal.push(false);
                let rest = &input[index + c.len_utf8()..];
                word.text.push_str(rest);
                word.literal.resize(word.text.len(), true);
                started = true;
                break;
            }
            _ => {
                word.text.push(c);
                word.literal
                    .extend(std::iter::repeat_n(quoted, c.len_utf8()));
                started = true;
            }
        }
        if out.len() > 1024 {
            return Err("Too many query tokens".into());
        }
    }
    if quoted {
        return Err("Unclosed quote".into());
    }
    flush(&mut out, &mut word, &mut started);
    Ok(out)
}
