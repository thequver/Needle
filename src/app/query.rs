mod date;
mod lexer;
mod transform;
mod value;

use crate::{app::index::Entry, os};
use lexer::{normalized, Token, Word};
use regex::{Regex, RegexBuilder};
use std::cell::OnceCell;
use value::{size_numeric, Numeric};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub case: bool,
    pub path: bool,
    pub regex: bool,
    pub kind: Kind,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    All,
    Files,
    Folders,
}
#[derive(Debug)]
pub struct Query {
    expr: Expr,
    kind: Kind,
    transforms: Vec<transform::Transform>,
}
#[derive(Debug)]
enum Expr {
    All,
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Text(Field, Matcher),
    Ext(Vec<String>, bool),
    Dir(bool),
    Size(Numeric<u64>),
    Date(Property, Numeric<i64>),
    Length(Numeric<u64>),
    Attributes(u32),
    Unknown(Property),
    Present(Property),
}
#[derive(Debug)]
enum Matcher {
    Literal(String, bool),
    Regex(Regex),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Name,
    Path,
    Parent,
    Stem,
    Extension,
    Content,
}
#[derive(Debug, Clone, Copy)]
enum Property {
    Size,
    Modified,
    Created,
    Accessed,
}
impl Property {
    fn get(self, e: &Entry) -> Option<i128> {
        match self {
            Self::Size => e.size().map(i128::from),
            Self::Modified => e.modified().map(i128::from),
            Self::Created => e.created().map(i128::from),
            Self::Accessed => e.accessed().map(i128::from),
        }
    }
}

// One content read per entry even with many content predicates or an independent
// filter. The cache lives only for this entry and is dropped before the next one.
pub struct Evaluation<'a> {
    entry: &'a Entry,
    text: OnceCell<Result<String, String>>,
    path: OnceCell<std::path::PathBuf>,
    path_lower: OnceCell<String>,
    limit: usize,
    current: &'a dyn Fn() -> bool,
}
impl<'a> Evaluation<'a> {
    pub fn new(entry: &'a Entry, limit: usize, current: &'a dyn Fn() -> bool) -> Self {
        Self {
            entry,
            text: OnceCell::new(),
            path: OnceCell::new(),
            path_lower: OnceCell::new(),
            limit,
            current,
        }
    }
    fn path(&self) -> &std::path::Path {
        self.path.get_or_init(|| self.entry.path())
    }
    fn path_lower(&self) -> &str {
        self.path_lower
            .get_or_init(|| self.path().to_string_lossy().to_lowercase())
    }
    fn content(&self) -> Result<&str, String> {
        self.text
            .get_or_init(|| os::content::read_text(self.path(), self.limit, self.current))
            .as_deref()
            .map_err(Clone::clone)
    }
}
impl Matcher {
    fn matches(&self, raw: &str, lower: Option<&str>) -> bool {
        match self {
            Self::Literal(s, true) => raw.contains(s),
            Self::Literal(s, false) => {
                lower.map_or_else(|| raw.to_lowercase().contains(s), |l| l.contains(s))
            }
            Self::Regex(r) => r.is_match(raw),
        }
    }
}
impl Expr {
    fn cost(&self) -> u8 {
        match self {
            Self::Text(Field::Content, _) => 10,
            Self::And(v) | Self::Or(v) => v.iter().map(Self::cost).max().unwrap_or(0),
            Self::Not(v) => v.cost(),
            _ => 0,
        }
    }
    fn evaluate(&self, ctx: &Evaluation<'_>) -> Result<bool, String> {
        let e = ctx.entry;
        Ok(match self {
            Self::All => true,
            Self::And(v) => {
                for x in v {
                    if !x.evaluate(ctx)? {
                        return Ok(false);
                    }
                }
                true
            }
            Self::Or(v) => {
                for x in v {
                    if x.evaluate(ctx)? {
                        return Ok(true);
                    }
                }
                false
            }
            Self::Not(x) => !x.evaluate(ctx)?,
            Self::Dir(dir) => e.is_dir == *dir,
            Self::Ext(exts, case) => {
                let name = if *case {
                    e.name()
                } else {
                    std::borrow::Cow::Borrowed(e.name_lower())
                };
                !e.is_dir
                    && exts
                        .iter()
                        .any(|s| s == name.rsplit_once('.').map_or("", |(_, ext)| ext))
            }
            Self::Text(Field::Name, m) => match m {
                Matcher::Literal(_, false) => m.matches(e.name_lower(), Some(e.name_lower())),
                _ => m.matches(&e.name(), Some(e.name_lower())),
            },
            Self::Text(Field::Path, m) => m.matches(
                &ctx.path().to_string_lossy(),
                matches!(m, Matcher::Literal(_, false)).then(|| ctx.path_lower()),
            ),
            Self::Text(Field::Parent, m) => m.matches(&e.parent(), Some(e.parent_lower())),
            Self::Text(Field::Stem, m) => m.matches(
                e.native_name()
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .as_ref(),
                None,
            ),
            Self::Text(Field::Extension, m) => {
                !e.is_dir
                    && m.matches(
                        e.native_name()
                            .extension()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .as_ref(),
                        None,
                    )
            }
            Self::Text(Field::Content, m) => {
                if e.is_link || e.attributes & 0x400 != 0 {
                    return Err("content not read through symlinks/reparse points".into());
                }
                e.size().is_some() && m.matches(ctx.content()?, None)
            }
            Self::Size(n) => e.size().is_some_and(|v| n.test(v)),
            Self::Date(p, n) => p.get(e).is_some_and(|v| n.test(v as i64)),
            Self::Length(n) => n.test(e.name().chars().count() as u64),
            Self::Attributes(bits) => e.attributes & bits == *bits,
            Self::Unknown(p) => p.get(e).is_none(),
            Self::Present(p) => p.get(e).is_some_and(|v| v != 0),
        })
    }
}
#[derive(Clone, Copy, Default)]
struct Context {
    options: Options,
    field: Option<Field>,
    whole: bool,
    prefix: bool,
    suffix: bool,
    words: bool,
    no_wildcards: bool,
    wildcards: bool,
    utc: bool,
    function: Option<Function>,
}
#[derive(Clone, Copy)]
enum Function {
    Size,
    Date(Property),
    Length,
    Attributes,
    Ext,
}
impl Context {
    fn modifier(&mut self, name: &str) -> bool {
        match normalized(name).as_str() {
            "case" => self.options.case = true,
            "nocase" => self.options.case = false,
            "path" => self.field = Some(Field::Path),
            "name" | "nopath" => self.field = Some(Field::Name),
            "parent" => {
                self.field = Some(Field::Parent);
                self.whole = true;
            }
            "stem" | "namepart" => self.field = Some(Field::Stem),
            "extension" => self.field = Some(Field::Extension),
            "content" => self.field = Some(Field::Content),
            "regex" => self.options.regex = true,
            "noregex" => self.options.regex = false,
            "file" | "nofolder" => self.options.kind = Kind::Files,
            "folder" | "nofile" => self.options.kind = Kind::Folders,
            "wholefilename" | "wfn" | "whole" => self.whole = true,
            "nowholefilename" | "nowfn" | "nowhole" => self.whole = false,
            "wholewords" | "ww" => self.words = true,
            "nowholewords" | "noww" => self.words = false,
            "prefix" => self.prefix = true,
            "noprefix" => self.prefix = false,
            "suffix" => self.suffix = true,
            "nosuffix" => self.suffix = false,
            "wildcards" => {
                self.wildcards = true;
                self.no_wildcards = false;
            }
            "nowildcards" => {
                self.no_wildcards = true;
                self.wildcards = false;
            }
            "utc" => self.utc = true,
            "ext" => self.function = Some(Function::Ext),
            "size" => self.function = Some(Function::Size),
            "len" => self.function = Some(Function::Length),
            "dm" | "datemodified" => self.function = Some(Function::Date(Property::Modified)),
            "dc" | "datecreated" => self.function = Some(Function::Date(Property::Created)),
            "da" | "dateaccessed" => self.function = Some(Function::Date(Property::Accessed)),
            "attributes" | "attrib" | "attribute" => self.function = Some(Function::Attributes),
            _ => return false,
        }
        true
    }
    fn restrict(self, expr: Expr) -> Expr {
        match self.options.kind {
            Kind::All => expr,
            Kind::Files => Expr::And(vec![Expr::Dir(false), expr]),
            Kind::Folders => Expr::And(vec![Expr::Dir(true), expr]),
        }
    }
}
fn known_prefix(s: &str) -> bool {
    Context::default().modifier(s)
}
impl Query {
    pub fn compile(input: &str, options: Options) -> Result<Self, String> {
        if input.len() > 4096 {
            return Err("Query exceeds 4096 bytes".into());
        }
        let mut context = Context {
            options: Options {
                kind: Kind::All,
                ..options
            },
            ..Context::default()
        };
        let mut transforms = Vec::new();
        let expr = if options.regex && !input.is_empty() {
            let field = if options.path {
                Field::Path
            } else {
                Field::Name
            };
            Expr::Text(
                field,
                matcher(
                    &Word {
                        text: input.into(),
                        literal: vec![false; input.len()],
                    },
                    context,
                    false,
                )?,
            )
        } else {
            let mut parser = Parser {
                tokens: {
                    let mut tokens = lexer::lex(input)?;
                    transforms = transform::extract(&mut tokens)?;
                    tokens
                },
                pos: 0,
            };
            if parser.tokens.is_empty() {
                Expr::All
            } else {
                let expr = parser.and(0, &mut context)?;
                if parser.pos != parser.tokens.len() {
                    return Err("Unexpected closing group".into());
                }
                expr
            }
        };
        Ok(Self {
            expr,
            kind: options.kind,
            transforms,
        })
    }
    pub fn transform(
        &self,
        result: &mut super::search::Results,
        current: &impl Fn() -> bool,
    ) -> bool {
        self.transforms.iter().all(|t| t.apply(result, current))
    }
    pub fn cost(&self) -> u8 {
        self.expr.cost()
    }
    pub fn evaluate(&self, ctx: &Evaluation<'_>) -> Result<bool, String> {
        let kind = match self.kind {
            Kind::All => true,
            Kind::Files => !ctx.entry.is_dir,
            Kind::Folders => ctx.entry.is_dir,
        };
        if !kind {
            return Ok(false);
        }
        self.expr.evaluate(ctx)
    }
}
struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}
impl Parser {
    // OR deliberately binds more tightly than implicit AND, as in Everything.
    fn and(&mut self, depth: usize, context: &mut Context) -> Result<Expr, String> {
        let mut xs = Vec::new();
        while self.pos < self.tokens.len() && !matches!(self.tokens[self.pos], Token::R(_)) {
            xs.push(self.or(depth, context)?);
        }
        collapse(xs, false)
    }
    fn or(&mut self, depth: usize, context: &mut Context) -> Result<Expr, String> {
        let mut xs = vec![self.atom(depth, context)?];
        while self.tokens.get(self.pos) == Some(&Token::Or) {
            self.pos += 1;
            xs.push(self.atom(depth, context)?);
        }
        collapse(xs, true)
    }
    fn group(&mut self, depth: usize, mut context: Context, opening: char) -> Result<Expr, String> {
        let inherited = context;
        self.pos += 1;
        let expr = self.and(depth + 1, &mut context)?;
        let closing = if opening == '<' { '>' } else { ')' };
        if self.tokens.get(self.pos) != Some(&Token::R(closing)) {
            return Err("Unclosed or mismatched group".into());
        }
        self.pos += 1;
        Ok(inherited.restrict(expr))
    }
    fn atom(&mut self, depth: usize, scope: &mut Context) -> Result<Expr, String> {
        if depth >= 32 {
            return Err("Query nesting exceeds 32 levels".into());
        }
        // Global modifiers affect only the remainder of the current group.
        while let Some(Token::Word(word)) = self.tokens.get(self.pos) {
            if !word.text.starts_with('?') || word.literal[0] {
                break;
            }
            let mut word = word.tail(1);
            let mut candidate = *scope;
            let mut changed = false;
            loop {
                if word.text.starts_with("::") && !word.literal[0] && !word.literal[1] {
                    word = word.tail(2);
                }
                let Some(colon) = word.text.find(':') else {
                    break;
                };
                if word.literal[..=colon].iter().any(|b| *b)
                    || !candidate.modifier(&word.text[..colon])
                {
                    break;
                }
                changed = true;
                word = word.tail(colon + 1);
            }
            if !changed {
                break;
            }
            *scope = candidate;
            if !word.text.is_empty() {
                self.tokens[self.pos] = Token::Word(word);
                break;
            }
            self.pos += 1;
            if self.pos == self.tokens.len()
                || matches!(self.tokens.get(self.pos), Some(Token::R(_)))
            {
                return Ok(scope.restrict(Expr::All));
            }
        }
        let mut context = *scope;
        match self.tokens.get(self.pos) {
            Some(Token::Not) => {
                self.pos += 1;
                Ok(Expr::Not(Box::new(self.atom(depth + 1, &mut context)?)))
            }
            Some(Token::L(c)) => self.group(depth, context, *c),
            Some(Token::Word(word)) => {
                let mut word = word.clone();
                self.pos += 1;
                loop {
                    if word.text.starts_with("::") && !word.literal[0] && !word.literal[1] {
                        word = word.tail(2);
                    }
                    let Some(colon) = word.text.find(':') else {
                        break;
                    };
                    if word.literal[..=colon].iter().any(|b| *b)
                        || !context.modifier(&word.text[..colon])
                    {
                        break;
                    }
                    word = word.tail(colon + 1);
                }
                if word.text.is_empty() {
                    if let Some(Token::L(c)) = self.tokens.get(self.pos) {
                        return self.group(depth, context, *c);
                    }
                }
                Ok(context.restrict(term(&word, context)?))
            }
            _ => Err("Expected search term".into()),
        }
    }
}
fn collapse(mut xs: Vec<Expr>, or: bool) -> Result<Expr, String> {
    if xs.is_empty() {
        return Err("Missing search term".into());
    }
    if xs.len() == 1 {
        Ok(xs.remove(0))
    } else {
        xs.sort_by_key(Expr::cost);
        Ok(if or { Expr::Or(xs) } else { Expr::And(xs) })
    }
}
fn term(word: &Word, context: Context) -> Result<Expr, String> {
    let text = word.text.as_str();
    if let Some((prefix, _)) = text.split_once(':') {
        if !word.literal[..=prefix.len()].iter().any(|b| *b)
            && matches!(normalized(prefix).as_str(), "dupe" | "distinct" | "unique")
        {
            return Err("Result modifiers must be top-level AND terms; file:/folder: prefixes are supported".into());
        }
    }
    if let Some(function) = context.function {
        let property = match function {
            Function::Size => Some(Property::Size),
            Function::Date(p) => Some(p),
            _ => None,
        };
        if let Some(p) = property {
            if text.eq_ignore_ascii_case("unknown") {
                return Ok(Expr::Unknown(p));
            }
            if text.is_empty() {
                return Ok(Expr::Present(p));
            }
        }
        if !matches!(function, Function::Ext) {
            let parts = word.split_list();
            if parts.len() > 1 {
                return collapse(
                    parts
                        .iter()
                        .map(|w| term(w, context))
                        .collect::<Result<Vec<_>, _>>()?,
                    true,
                );
            }
        }
        return match function {
            Function::Size => Ok(Expr::Size(size_numeric(text)?)),
            Function::Length => Ok(Expr::Length(value::numeric(text, |s| {
                s.parse()
                    .map_err(|_| "len: expects a nonnegative integer".into())
            })?)),
            Function::Date(p) => Ok(Expr::Date(p, date::date_numeric(text, context.utc)?)),
            Function::Attributes => {
                let bits = if let Some(hex) = text.strip_prefix("0x") {
                    u32::from_str_radix(hex, 16).map_err(|_| "Invalid hexadecimal attributes")?
                } else if text.bytes().all(|c| c.is_ascii_digit()) && !text.is_empty() {
                    text.parse().map_err(|_| "Invalid attributes")?
                } else {
                    let mut bits = 0;
                    for c in text.chars() {
                        bits |= os::metadata::ATTRIBUTES
                            .iter()
                            .find(|(x, _)| *x == c.to_ascii_uppercase())
                            .ok_or_else(|| format!("Unknown attribute: {c}"))?
                            .1;
                    }
                    bits
                };
                Ok(Expr::Attributes(bits))
            }
            Function::Ext => Ok(Expr::Ext(
                word.split_list()
                    .iter()
                    .map(|w| {
                        if context.options.case {
                            w.text.trim_start_matches('.').to_owned()
                        } else {
                            w.text.trim_start_matches('.').to_lowercase()
                        }
                    })
                    .collect(),
                context.options.case,
            )),
        };
    }
    // Built-in macros remain literal when their name/colon was quoted.
    let ext = if !word.literal.iter().any(|b| *b) {
        match text.to_ascii_lowercase().as_str() {
            "audio:" => Some("aac;aif;aiff;flac;m4a;mid;midi;mp3;ogg;opus;wav;wma"),
            "video:" => Some("avi;flv;m4v;mkv;mov;mp4;mpeg;mpg;webm;wmv"),
            "image:" | "pic:" => Some("avif;bmp;gif;heic;ico;jpeg;jpg;png;svg;tif;tiff;webp"),
            "doc:" => {
                Some("csv;doc;docx;epub;htm;html;md;odt;ods;odp;pdf;ppt;pptx;rtf;tex;txt;xls;xlsx")
            }
            "exe:" => Some("bat;cmd;com;exe;msi;ps1;sh;appimage"),
            "zip:" => Some("7z;bz2;gz;rar;tar;tgz;xz;zip;zst"),
            _ => None,
        }
    } else {
        None
    };
    if let Some(ext) = ext {
        return Ok(Expr::Ext(
            ext.split(';').map(str::to_owned).collect(),
            false,
        ));
    }
    let field = context.field.unwrap_or(
        if context.options.path
            || (!context.options.regex
                && (text.contains(['/', '\\']) || (text.len() == 2 && text.ends_with(':'))))
        {
            Field::Path
        } else {
            Field::Name
        },
    );
    if field != Field::Content {
        let parts = word.split_list();
        if parts.len() > 1 {
            return collapse(
                parts
                    .iter()
                    .map(|w| term(w, context))
                    .collect::<Result<Vec<_>, _>>()?,
                true,
            );
        }
    }
    Ok(Expr::Text(
        field,
        matcher(word, context, field == Field::Content)?,
    ))
}
fn matcher(word: &Word, context: Context, content: bool) -> Result<Matcher, String> {
    let text = &word.text;
    let wildcards = !context.options.regex
        && !context.no_wildcards
        && (!content || context.wildcards)
        && text
            .char_indices()
            .any(|(i, c)| matches!(c, '*' | '?') && !word.literal[i]);
    if !context.options.regex
        && !wildcards
        && !context.whole
        && !context.words
        && !context.prefix
        && !context.suffix
    {
        return Ok(Matcher::Literal(
            if context.options.case {
                text.clone()
            } else {
                text.to_lowercase()
            },
            context.options.case,
        ));
    }
    let mut pattern = if context.options.regex {
        text.clone()
    } else {
        let mut out = String::new();
        let mut chars = text.char_indices().peekable();
        while let Some((index, c)) = chars.next() {
            match c {
                '*' if wildcards && !word.literal[index] => {
                    if chars
                        .peek()
                        .is_some_and(|(i, c)| *c == '*' && !word.literal[*i])
                    {
                        chars.next();
                        out.push_str("[\\s\\S]*");
                    } else {
                        out.push_str(if cfg!(windows) { "[^\\\\]*" } else { "[^/]*" });
                    }
                }
                '?' if wildcards && !word.literal[index] => {
                    out.push_str(if cfg!(windows) { "[^\\\\]" } else { "[^/]" })
                }
                _ => out.push_str(&regex::escape(&c.to_string())),
            }
        }
        out
    };
    if context.words {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    if context.whole || wildcards {
        pattern = format!(r"\A(?:{pattern})\z");
    } else {
        if context.prefix {
            pattern = format!(r"\A(?:{pattern})");
        }
        if context.suffix {
            pattern = format!(r"(?:{pattern})\z");
        }
    }
    RegexBuilder::new(&pattern)
        .case_insensitive(!context.options.case)
        .size_limit(2 * 1024 * 1024)
        .build()
        .map(Matcher::Regex)
        .map_err(|e| e.to_string())
}
