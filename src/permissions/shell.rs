//! A small shell parser for permission checks: splits a command line into
//! the commands it runs (see `spec/config-permissions.md`,
//! "Commands with several parts"). It does not run or expand anything. What it cannot read safely
//! is an error, and the call then asks.

/// The commands of a command line, also those inside substitutions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    pub parts: Vec<Part>,
    /// Pipelines of two or more parts, as indexes into `parts`, in order.
    pub pipelines: Vec<Vec<usize>>,
    /// The words the `for` loops go through and the values of assignments:
    /// not commands, but `$NAME` hands them to commands.
    pub values: Vec<Word>,
}

/// One simple command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    /// The command as written (without operators around it).
    pub text: String,
    /// Words with quotes removed, leading assignments included.
    pub words: Vec<Word>,
    /// How many of `words` are leading `NAME=value` assignments.
    pub assignments: usize,
    pub redirects: Vec<Redirect>,
    /// A here document is its input.
    pub here: bool,
}

impl Part {
    /// The words after the assignments: the command and its arguments.
    pub fn command(&self) -> &[Word] {
        self.words.get(self.assignments..).unwrap_or(&[])
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// Contains an expansion (`$X`, `$( )`, backticks), so its value is
    /// only known when the shell runs it.
    pub dynamic: bool,
    /// For a word that is `$NAME` or `${NAME}` followed by plain text
    /// only: the name. `text` is then the text after it.
    pub lead_var: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub write: bool,
    pub target: Word,
}

/// Parses a command line.
pub fn parse(src: &str) -> Result<Script, String> {
    let mut lexer = Lexer {
        chars: src.char_indices().collect(),
        src,
        pos: 0,
        depth: 0,
        ends: Vec::new(),
        here: Vec::new(),
        joined: 0,
    };
    let mut script = Script::default();
    lexer.list(&mut script, None)?;
    Ok(script)
}

/// Splits a pattern or a simple text into words, like the shell, with `|`
/// as its own word. No expansions, no other operators.
pub fn split_words(src: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = src.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '|' => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
                words.push("|".into());
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => cur.push(c),
                        None => return Err("unbalanced quotes".into()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => cur.push(c),
                            Some(c) => {
                                cur.push('\\');
                                cur.push(c);
                            }
                            None => return Err("unbalanced quotes".into()),
                        },
                        Some(c) => cur.push(c),
                        None => return Err("unbalanced quotes".into()),
                    }
                }
            }
            '\\' => {
                in_word = true;
                match chars.next() {
                    Some(c) => cur.push(c),
                    None => cur.push('\\'),
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    Ok(words)
}

/// Quotes a word so that [`split_words`] gives it back unchanged.
pub fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| !c.is_whitespace() && !matches!(c, '\'' | '"' | '\\' | '|'));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Words that only structure a command: skipped at the start of a part.
const SKIPPED: [&str; 10] = [
    "!", "{", "}", "do", "then", "else", "elif", "if", "while", "until",
];
/// Words that end a compound command; a part of only these runs nothing.
const CLOSING: [&str; 4] = ["fi", "done", "esac", "}"];
/// Constructs the checker does not follow.
const UNSUPPORTED: [&str; 7] = [
    "for", "case", "select", "function", "coproc", "eval", "trap",
];
const MAX_DEPTH: usize = 20;
/// The most entries of the pipelines a line may stand for, when commands
/// in loops and groups are piped, so that it cannot keep the server busy.
const MAX_JOINED: usize = 100_000;
/// Asks for every here document whose text the shell would expand, or
/// whose end the checker could see elsewhere than the shell.
const HERE: &str = "only here documents with a quoted marker (<<'EOF') are supported";

struct Lexer<'a> {
    src: &'a str,
    chars: Vec<(usize, char)>,
    pos: usize,
    depth: usize,
    /// Closing characters of the open substitutions, innermost last.
    ends: Vec<char>,
    /// The here documents whose text starts after this line.
    here: Vec<Here>,
    /// See [`MAX_JOINED`].
    joined: usize,
}

/// A here document: `<<'EOF'`.
struct Here {
    marker: String,
    /// `<<-`: tabs before the marker are dropped.
    tabs: bool,
    /// Where the line with the `<<` ends.
    line_end: usize,
}

/// The blocks and the pipeline a list is in.
struct Flow {
    /// The pipelines up to here, as indexes of parts: several when a block
    /// is in the pipeline, as each of its commands reads and writes it.
    paths: Vec<Vec<usize>>,
    /// The open blocks, innermost last.
    blocks: Vec<Block>,
    /// The header of a `for` was read: `do` comes next.
    needs_do: bool,
}

/// A loop, an `if` or a group.
struct Block {
    /// The number of parts before it.
    start: usize,
    /// The pipelines into it.
    feeds: Vec<Vec<usize>>,
    is_for: bool,
}

impl Default for Flow {
    fn default() -> Flow {
        Flow {
            paths: vec![Vec::new()],
            blocks: Vec::new(),
            needs_do: false,
        }
    }
}

/// A part being built.
#[derive(Default)]
struct Building {
    start: Option<usize>,
    end: usize,
    words: Vec<Word>,
    /// Where each of `words` is in the source.
    spans: Vec<(usize, usize)>,
    redirects: Vec<Redirect>,
    here: bool,
    /// It ends a block; more words or redirections are for the block.
    closes: bool,
    /// The part started with `(`: a subshell is not allowed after words.
    has_words: bool,
}

impl<'a> Lexer<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).map(|&(_, c)| c)
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).map(|&(_, c)| c)
    }

    fn offset(&self) -> usize {
        self.chars.get(self.pos).map_or(self.src.len(), |&(i, _)| i)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    /// A list of commands up to `end` (`)` or a backtick) or the end of input.
    fn list(&mut self, script: &mut Script, end: Option<char>) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("nested too deeply".into());
        }
        if let Some(end) = end {
            self.ends.push(end);
        }
        let mut part = Building::default();
        let mut flow = Flow::default();
        loop {
            let Some(c) = self.peek() else {
                if end.is_some() {
                    return Err("unbalanced parentheses or backticks".into());
                }
                break;
            };
            if Some(c) == end {
                self.bump();
                break;
            }
            match c {
                ' ' | '\t' => {
                    self.bump();
                }
                '\\' if self.peek_at(1) == Some('\n') => {
                    self.pos += 2;
                }
                '#' => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.bump();
                    }
                }
                '\n' | ';' => {
                    self.bump();
                    if c == ';' && self.peek() == Some(';') {
                        return Err("`;;` (case) is not supported".into());
                    }
                    self.finish(script, &mut part, &mut flow, false)?;
                    if c == '\n' {
                        self.here_texts()?;
                    }
                }
                '&' if self.peek_at(1) == Some('>') => self.redirect(script, &mut part, None)?,
                '&' => {
                    self.bump();
                    if self.peek() == Some('&') {
                        self.bump();
                    }
                    self.finish(script, &mut part, &mut flow, false)?;
                }
                '|' => {
                    self.bump();
                    let pipe = match self.peek() {
                        Some('|') => {
                            self.bump();
                            false
                        }
                        Some('&') => {
                            self.bump();
                            true
                        }
                        _ => true,
                    };
                    if part.words.is_empty() && part.redirects.is_empty() {
                        return Err("missing command before `|`".into());
                    }
                    self.finish(script, &mut part, &mut flow, pipe)?;
                }
                '(' => {
                    if part.has_words {
                        return Err("function definitions are not supported".into());
                    }
                    self.bump();
                    let block = self.block(script, &flow, false)?;
                    let mut inner = Script::default();
                    self.list(&mut inner, Some(')'))?;
                    append(script, inner);
                    flow.paths = self.joined(block, script.parts.len())?;
                    part.closes = true;
                }
                ')' => return Err("unbalanced parentheses".into()),
                '<' | '>' if self.peek_at(1) != Some('(') => {
                    self.redirect(script, &mut part, None)?
                }
                c if c.is_ascii_digit() && self.is_fd_redirect() => {
                    self.bump();
                    self.redirect(script, &mut part, Some(c))?;
                }
                _ => {
                    let start = self.offset();
                    let word = self.word(script)?;
                    part.start.get_or_insert(start);
                    part.end = self.offset();
                    part.words.push(word);
                    part.spans.push((start, part.end));
                    part.has_words = true;
                }
            }
        }
        self.finish(script, &mut part, &mut flow, false)?;
        if flow.needs_do || flow.blocks.iter().any(|b| b.is_for) {
            return Err("a `for` loop without `do` or `done`".into());
        }
        if end.is_some() {
            self.ends.pop();
        } else if !self.here.is_empty() {
            return Err("a here document without its text".into());
        }
        self.depth -= 1;
        Ok(())
    }

    /// A digit directly followed by `<` or `>`: a file descriptor.
    fn is_fd_redirect(&self) -> bool {
        let at_word_start = self.pos == 0
            || self
                .chars
                .get(self.pos - 1)
                .is_some_and(|&(_, c)| c.is_whitespace() || ";&|()".contains(c));
        at_word_start && matches!(self.peek_at(1), Some('<' | '>'))
    }

    fn redirect(
        &mut self,
        script: &mut Script,
        part: &mut Building,
        fd: Option<char>,
    ) -> Result<(), String> {
        let start = self.offset();
        part.start
            .get_or_insert(start.saturating_sub(usize::from(fd.is_some())));
        let first = self.bump();
        let mut write = first != Some('<');
        if first == Some('&') {
            self.bump(); // `>` of `&>`
        }
        match (first, self.peek()) {
            (Some('<'), Some('<')) => {
                self.bump();
                if self.peek() == Some('<') {
                    // Here-string: the word is data, not a file.
                    self.bump();
                    self.skip_blanks();
                    self.word(script)?;
                    part.end = self.offset();
                    return Ok(());
                }
                let here = self.here_marker()?;
                self.here.push(here);
                part.here = true;
                part.end = self.offset();
                return Ok(());
            }
            (Some('<'), Some('>')) => {
                self.bump();
                write = true;
            }
            (Some('>' | '&'), Some('>' | '|')) => {
                self.bump();
            }
            (Some('<' | '>'), Some('&')) => {
                // Duplicating a descriptor: `2>&1`, `>&-`; `>&file` writes.
                self.bump();
                self.skip_blanks();
                let target = self.word(script)?;
                part.end = self.offset();
                if !target.text.chars().all(|c| c.is_ascii_digit() || c == '-') {
                    part.redirects.push(Redirect { write, target });
                }
                return Ok(());
            }
            _ => {}
        }
        self.skip_blanks();
        if self.peek().is_none_or(|c| "\n;&|()<>".contains(c)) {
            return Err("redirection without a file".into());
        }
        let target = self.word(script)?;
        part.end = self.offset();
        part.redirects.push(Redirect { write, target });
        Ok(())
    }

    /// The marker of a here document, after `<<`. It has to be quoted, so
    /// that the shell hands on the text as it is, and plain otherwise.
    fn here_marker(&mut self) -> Result<Here, String> {
        // In `$( )` and backticks, shells find the end in different ways.
        if !self.ends.is_empty() {
            return Err("here documents in a substitution or subshell are not supported".into());
        }
        let tabs = self.peek() == Some('-');
        if tabs {
            self.bump();
        }
        self.skip_blanks();
        let quote = self.bump();
        let mut marker = String::new();
        while let Some(c) = self
            .peek()
            .filter(|c| c.is_ascii_alphanumeric() || "_-.".contains(*c))
        {
            marker.push(c);
            self.bump();
        }
        let closed = match quote {
            Some('\'' | '"') => self.bump() == quote,
            Some('\\') => true,
            _ => false,
        };
        if marker.is_empty() || !closed || self.peek().is_none_or(|c| !" \t\n;&|<>".contains(c)) {
            return Err(HERE.into());
        }
        let line_end = self
            .chars
            .iter()
            .skip(self.pos)
            .position(|&(_, c)| c == '\n')
            .map_or(self.chars.len(), |n| self.pos + n);
        Ok(Here {
            marker,
            tabs,
            line_end,
        })
    }

    /// Skips the texts of the here documents, after the end of their line.
    fn here_texts(&mut self) -> Result<(), String> {
        let here = std::mem::take(&mut self.here);
        // A word or a substitution went over the end of the line.
        if here
            .iter()
            .any(|h| h.line_end + 1 != self.pos || !self.ends.is_empty())
        {
            return Err(HERE.into());
        }
        for here in here {
            loop {
                if self.peek().is_none() {
                    return Err("a here document without its end".into());
                }
                let mut line = String::new();
                while let Some(c) = self.bump().filter(|c| *c != '\n') {
                    line.push(c);
                }
                let line = if here.tabs {
                    line.trim_start_matches('\t')
                } else {
                    line.as_str()
                };
                if line == here.marker {
                    break;
                }
            }
        }
        Ok(())
    }

    fn skip_blanks(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.bump();
        }
    }

    /// One word; commands in its substitutions are added to `script`.
    fn word(&mut self, script: &mut Script) -> Result<Word, String> {
        let mut word = Word::default();
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\n' | ';' | '&' | '|' | ')' | '<' | '>' => {
                    // `<(` and `>(` inside a word are process substitutions.
                    if matches!(c, '<' | '>') && self.peek_at(1) == Some('(') {
                        self.pos += 2;
                        let mut inner = Script::default();
                        self.list(&mut inner, Some(')'))?;
                        append(script, inner);
                        word.dynamic = true;
                        word.lead_var = None;
                        continue;
                    }
                    break;
                }
                '(' => {
                    if word.text.is_empty() && !word.dynamic {
                        break;
                    }
                    return Err("function definitions are not supported".into());
                }
                '\'' => {
                    self.bump();
                    loop {
                        match self.bump() {
                            Some('\'') => break,
                            Some(c) => word.text.push(c),
                            None => return Err("unbalanced quotes".into()),
                        }
                    }
                }
                '"' => {
                    self.bump();
                    loop {
                        match self.peek() {
                            Some('"') => {
                                self.bump();
                                break;
                            }
                            Some('\\') => {
                                self.bump();
                                match self.bump() {
                                    Some(c @ ('"' | '\\' | '$' | '`')) => word.text.push(c),
                                    Some('\n') => {}
                                    Some(c) => {
                                        word.text.push('\\');
                                        word.text.push(c);
                                    }
                                    None => return Err("unbalanced quotes".into()),
                                }
                            }
                            Some('$') => self.dollar(script, &mut word, true)?,
                            Some('`') => self.backtick(script, &mut word)?,
                            Some(c) => {
                                self.bump();
                                word.text.push(c);
                            }
                            None => return Err("unbalanced quotes".into()),
                        }
                    }
                }
                '\\' => {
                    self.bump();
                    match self.bump() {
                        Some('\n') | None => {}
                        Some(c) => word.text.push(c),
                    }
                }
                '$' => self.dollar(script, &mut word, false)?,
                '`' if self.ends.last() == Some(&'`') => break,
                '`' => self.backtick(script, &mut word)?,
                '{' if self.brace_ahead() => {
                    // Brace expansion (bash): one word may become several.
                    self.bump();
                    word.text.push('{');
                    word.dynamic = true;
                    word.lead_var = None;
                }
                c => {
                    self.bump();
                    word.text.push(c);
                }
            }
        }
        Ok(word)
    }

    /// An unquoted `{` here starts a brace expansion (`{a,b}`, `{1..3}`):
    /// a list or a range up to its `}`, within the word.
    fn brace_ahead(&self) -> bool {
        let mut level = 0usize;
        let mut list = false;
        let mut prev = '\0';
        for &(_, c) in self.chars.get(self.pos..).unwrap_or(&[]) {
            match c {
                '{' => level += 1,
                '}' => {
                    level = level.saturating_sub(1);
                    if level == 0 {
                        return list;
                    }
                }
                ',' if level == 1 => list = true,
                '.' if level == 1 && prev == '.' => list = true,
                c if c.is_whitespace() || ";&|()<>".contains(c) => return false,
                _ => {}
            }
            prev = c;
        }
        false
    }

    /// `$…` at the current position; `quoted`: inside `"…"`.
    fn dollar(&mut self, script: &mut Script, word: &mut Word, quoted: bool) -> Result<(), String> {
        let at_start = word.text.is_empty() && !word.dynamic;
        if let Some(name) = self.dollar_inner(script, word, quoted)? {
            word.lead_var = name.filter(|_| at_start);
        }
        Ok(())
    }

    /// Reads `$…`: `None` for a plain `$`, else the variable's name for
    /// `$NAME` and `${NAME}`.
    fn dollar_inner(
        &mut self,
        script: &mut Script,
        word: &mut Word,
        quoted: bool,
    ) -> Result<Option<Option<String>>, String> {
        self.bump();
        let mut name = None;
        match self.peek() {
            Some('(') if self.peek_at(1) == Some('(') => {
                self.pos += 2;
                self.arithmetic(script)?;
                word.dynamic = true;
            }
            Some('(') => {
                self.bump();
                let mut inner = Script::default();
                self.list(&mut inner, Some(')'))?;
                append(script, inner);
                word.dynamic = true;
            }
            Some('{') => {
                self.bump();
                let start = self.pos;
                self.parameter(script)?;
                let inner: String = self
                    .chars
                    .get(start..self.pos.saturating_sub(1))
                    .unwrap_or_default()
                    .iter()
                    .map(|(_, c)| *c)
                    .collect();
                if Self::is_name(&inner) {
                    name = Some(inner);
                }
                word.dynamic = true;
            }
            Some('\'') if !quoted => {
                // `$'…'`: escapes are not decoded, so the value is unknown.
                self.bump();
                loop {
                    match self.bump() {
                        // `dash` ends the string here, `bash` does not.
                        Some('\\') if self.peek() == Some('\'') => {
                            return Err("`\\'` in `$'…'` is not supported".into());
                        }
                        Some('\\') => {
                            self.bump();
                        }
                        Some('\'') => break,
                        Some(_) => {}
                        None => return Err("unbalanced quotes".into()),
                    }
                }
                word.dynamic = true;
            }
            Some(c) if c.is_ascii_alphanumeric() || "_?@*#!$-".contains(c) => {
                if c.is_ascii_alphabetic() || c == '_' {
                    let mut text = String::new();
                    while let Some(c) = self
                        .peek()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                    {
                        text.push(c);
                        self.bump();
                    }
                    name = Some(text);
                } else {
                    self.bump();
                }
                word.dynamic = true;
            }
            _ => {
                word.text.push('$');
                return Ok(None);
            }
        }
        Ok(Some(name))
    }

    /// A shell variable name: `[A-Za-z_][A-Za-z0-9_]*`.
    fn is_name(text: &str) -> bool {
        let mut chars = text.chars();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    }

    fn backtick(&mut self, script: &mut Script, word: &mut Word) -> Result<(), String> {
        self.bump();
        // The shell looks for the end first, whatever is quoted, and takes
        // backslashes off before it reads the commands.
        let end = self
            .chars
            .iter()
            .skip(self.pos)
            .position(|&(_, c)| matches!(c, '`' | '\\'))
            .map(|n| self.pos + n);
        let mut inner = Script::default();
        self.list(&mut inner, Some('`'))?;
        if end.map(|end| end + 1) != Some(self.pos) {
            return Err("quoted or escaped text in backticks is not supported; use $( )".into());
        }
        append(script, inner);
        word.dynamic = true;
        word.lead_var = None;
        Ok(())
    }

    /// The rest of `$((…))`. Its value is unknown, but substitutions in it
    /// run. Without `))` at the end it is `$( (…) … )` for `bash`.
    fn arithmetic(&mut self, script: &mut Script) -> Result<(), String> {
        let mut level = 2usize;
        while level > 0 {
            match self.peek() {
                Some('(') => level += 1,
                Some(')') if level == 2 => {
                    if self.peek_at(1) != Some(')') {
                        return Err("`$((` without `))` is not supported".into());
                    }
                    self.bump();
                    level = 0;
                }
                Some(')') => level -= 1,
                Some('$' | '`') => {
                    self.nested(script)?;
                    continue;
                }
                Some('\'' | '"' | '\\') => {
                    return Err("quotes in `$((…))` are not supported".into());
                }
                Some(_) => {}
                None => return Err("unbalanced brackets".into()),
            }
            self.bump();
        }
        Ok(())
    }

    /// The rest of `${…}`. Substitutions in it run. Shells find its end in
    /// different ways when it has quotes or braces.
    fn parameter(&mut self, script: &mut Script) -> Result<(), String> {
        loop {
            match self.peek() {
                Some('}') => {
                    self.bump();
                    return Ok(());
                }
                Some('$' | '`') => self.nested(script)?,
                Some('\\') => {
                    self.bump();
                    self.bump();
                }
                Some('\'' | '"' | '{') => {
                    return Err("quotes and braces in `${…}` are not supported".into());
                }
                Some('<' | '>') if self.peek_at(1) == Some('(') => {
                    return Err("`<(` in `${…}` is not supported".into());
                }
                Some(_) => {
                    self.bump();
                }
                None => return Err("unbalanced brackets".into()),
            }
        }
    }

    /// `$…` or backticks inside `${…}` or `$((…))`.
    fn nested(&mut self, script: &mut Script) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("nested too deeply".into());
        }
        let mut ignored = Word::default();
        if self.peek() == Some('`') {
            self.backtick(script, &mut ignored)?;
        } else {
            self.dollar(script, &mut ignored, true)?;
        }
        self.depth -= 1;
        Ok(())
    }

    /// Ends the current part; `pipe` says it is followed by `|`.
    fn finish(
        &mut self,
        script: &mut Script,
        part: &mut Building,
        flow: &mut Flow,
        pipe: bool,
    ) -> Result<(), String> {
        let mut built = std::mem::take(part);
        if self.follow_blocks(script, &mut built, flow, pipe)? {
            script.values.extend(assigned(&built.words));
            let closes = built.closes;
            if let Some(done) = make_part(self.src, built)? {
                if !closes {
                    self.count(flow.paths.len())?;
                    for path in &mut flow.paths {
                        path.push(script.parts.len());
                    }
                }
                script.parts.push(done);
            }
        }
        if !pipe {
            let paths = std::mem::replace(&mut flow.paths, vec![Vec::new()]);
            script
                .pipelines
                .extend(paths.into_iter().filter(|p| p.len() > 1));
        }
        Ok(())
    }

    fn count(&mut self, more: usize) -> Result<(), String> {
        self.joined = self.joined.saturating_add(more);
        if self.joined > MAX_JOINED {
            return Err("too many commands in pipelines".into());
        }
        Ok(())
    }

    /// A block that starts here.
    fn block(&mut self, script: &Script, flow: &Flow, is_for: bool) -> Result<Block, String> {
        self.count(flow.paths.iter().map(Vec::len).sum())?;
        Ok(Block {
            start: script.parts.len(),
            feeds: flow.paths.clone(),
            is_for,
        })
    }

    /// The pipelines through a block that ends before part `end`.
    fn joined(&mut self, block: Block, end: usize) -> Result<Vec<Vec<usize>>, String> {
        if block.start >= end {
            return Ok(block.feeds);
        }
        let mut out = Vec::new();
        for feed in &block.feeds {
            for part in block.start..end {
                self.count(feed.len() + 1)?;
                let mut path = feed.clone();
                path.push(part);
                out.push(path);
            }
        }
        Ok(out)
    }

    /// Follows the keywords of blocks at the start of a part. `false` for
    /// the header of a `for` loop: it runs nothing itself.
    fn follow_blocks(
        &mut self,
        script: &mut Script,
        built: &mut Building,
        flow: &mut Flow,
        pipe: bool,
    ) -> Result<bool, String> {
        // As written: a quoted `"for"` is a command, not a keyword.
        let src: &'a str = self.src;
        let raw: Vec<&str> = built
            .spans
            .iter()
            .map(|&(start, end)| src.get(start..end).unwrap_or(""))
            .collect();
        if flow.needs_do && !(raw.is_empty() && built.redirects.is_empty()) {
            if raw.first() != Some(&"do") {
                return Err("a `for` loop without `do`".into());
            }
            flow.needs_do = false;
        }
        for (at, word) in raw.iter().enumerate() {
            match *word {
                "while" | "until" | "if" | "{" => {
                    let block = self.block(script, flow, false)?;
                    flow.blocks.push(block);
                }
                "done" | "fi" | "}" => {
                    let Some(block) = flow.blocks.pop() else {
                        continue;
                    };
                    // What follows is for the loop: `done > out.txt`.
                    if block.is_for && raw.len() == at + 1 {
                        built.words.clear();
                    }
                    flow.paths = self.joined(block, script.parts.len())?;
                    built.closes = true;
                }
                "for" => {
                    let (Some(name), Some(&"in")) = (raw.get(at + 1), raw.get(at + 2)) else {
                        return Err("`for` without `in` is not supported".into());
                    };
                    if !Self::is_name(name) {
                        return Err("`for` without a variable is not supported".into());
                    }
                    // `for PATH in ./x` changes what later commands do.
                    if name.len() > 1 && !name.contains(|c: char| c.is_ascii_lowercase()) {
                        return Err(format!(
                            "`for {name}` may change a variable of the environment"
                        ));
                    }
                    if pipe
                        || flow.paths.iter().any(|p| !p.is_empty())
                        || !built.redirects.is_empty()
                        || built.here
                    {
                        return Err("a pipe or file into a `for` loop is not supported".into());
                    }
                    script.values.extend(built.words.drain(at + 3..));
                    let block = self.block(script, flow, true)?;
                    flow.blocks.push(block);
                    flow.needs_do = true;
                    return Ok(false);
                }
                word if SKIPPED.contains(&word) || CLOSING.contains(&word) => {}
                _ => break,
            }
        }
        Ok(true)
    }
}

/// Turns the collected words into a part, or `None` if it runs nothing.
fn make_part(src: &str, built: Building) -> Result<Option<Part>, String> {
    let mut words = built.words;
    let skip = words
        .iter()
        .take_while(|w| SKIPPED.contains(&w.text.as_str()))
        .count();
    words.drain(..skip);
    if words.iter().all(|w| CLOSING.contains(&w.text.as_str()))
        && built.redirects.is_empty()
        && !built.here
    {
        return Ok(None);
    }
    let assignments = words.iter().take_while(|w| is_assignment(&w.text)).count();
    if let Some(first) = words.get(assignments)
        && UNSUPPORTED.contains(&first.text.as_str())
    {
        return Err(format!("`{}` is not supported", first.text));
    }
    let changes = words.iter().any(|w| changes_commands(&w.text));
    if assignments == words.len() && built.redirects.is_empty() && !built.here && !changes {
        // Only assignments: nothing runs (substitutions were added already).
        return Ok(None);
    }
    let text = match built.start {
        Some(start) => src.get(start..built.end).unwrap_or("").trim().to_owned(),
        None => String::new(),
    };
    Ok(Some(Part {
        text,
        words,
        assignments,
        redirects: built.redirects,
        here: built.here,
    }))
}

/// The values a part assigns: `f=.env`, also after `export`.
fn assigned(words: &[Word]) -> Vec<Word> {
    const SETTERS: [&str; 5] = ["export", "readonly", "declare", "local", "typeset"];
    let mut command = false;
    words
        .iter()
        .skip_while(|w| SKIPPED.contains(&w.text.as_str()))
        .take_while(|w| {
            command = command || SETTERS.contains(&w.text.as_str());
            command || is_assignment(&w.text)
        })
        .filter(|w| is_assignment(&w.text))
        .filter_map(|w| {
            let (_, value) = w.text.split_once('=')?;
            Some(Word {
                text: value.to_owned(),
                dynamic: w.dynamic,
                lead_var: None,
            })
        })
        .collect()
}

/// `PATH=./x` and the like: later commands of the line run other programs
/// or behave in another way.
pub fn changes_commands(word: &str) -> bool {
    const NAMES: [&str; 14] = [
        "PATH",
        "IFS",
        "ENV",
        "BASH_ENV",
        "SHELL",
        "HOME",
        "CDPATH",
        "PAGER",
        "MANPAGER",
        "EDITOR",
        "VISUAL",
        "SHELLOPTS",
        "BASHOPTS",
        "PS4",
    ];
    const STARTS: [&str; 3] = ["LD_", "DYLD_", "GIT_"];
    is_assignment(word)
        && word.split_once('=').is_some_and(|(name, _)| {
            NAMES.contains(&name) || STARTS.iter().any(|s| name.starts_with(s))
        })
}

fn is_assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn append(script: &mut Script, inner: Script) {
    let base = script.parts.len();
    script.parts.extend(inner.parts);
    script.values.extend(inner.values);
    script.pipelines.extend(
        inner
            .pipelines
            .into_iter()
            .map(|p| p.into_iter().map(|i| i + base).collect()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of each part, `$` marking dynamic words.
    fn parts(src: &str) -> Vec<Vec<String>> {
        let script = parse(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        script
            .parts
            .iter()
            .map(|p| {
                p.words
                    .iter()
                    .map(|w| {
                        if w.dynamic {
                            format!("${}", w.text)
                        } else {
                            w.text.clone()
                        }
                    })
                    .collect()
            })
            .collect()
    }

    fn v(list: &[&[&str]]) -> Vec<Vec<String>> {
        list.iter()
            .map(|p| p.iter().map(|w| (*w).to_owned()).collect())
            .collect()
    }

    #[test]
    fn splits_parts() {
        let cases: &[(&str, &[&[&str]])] = &[
            ("cargo test", &[&["cargo", "test"]]),
            (
                "cargo test && rm -rf /",
                &[&["cargo", "test"], &["rm", "-rf", "/"]],
            ),
            ("a; b || c & d", &[&["a"], &["b"], &["c"], &["d"]]),
            ("a | b |& c", &[&["a"], &["b"], &["c"]]),
            ("a\nb", &[&["a"], &["b"]]),
            ("(cd x && make)", &[&["cd", "x"], &["make"]]),
            ("echo $(rm -rf x)", &[&["rm", "-rf", "x"], &["echo", "$"]]),
            ("echo `id`", &[&["id"], &["echo", "$"]]),
            (
                "diff <(ls a) <(ls b)",
                &[&["ls", "a"], &["ls", "b"], &["diff", "$", "$"]],
            ),
            (
                "git commit -m \"fix parse\"",
                &[&["git", "commit", "-m", "fix parse"]],
            ),
            ("echo 'a b' c\\ d", &[&["echo", "a b", "c d"]]),
            ("echo \"$HOME/x\"", &[&["echo", "$/x"]]),
            ("echo $((1+2))", &[&["echo", "$"]]),
            ("echo ${A:-b}", &[&["echo", "$"]]),
            ("ls # comment; rm x", &[&["ls"]]),
            ("echo a\\\nb", &[&["echo", "ab"]]),
            // Brace expansion is only known when the shell runs; `{}` and
            // a group are not one.
            ("echo {a,b} {1..3}", &[&["echo", "${a,b}", "${1..3}"]]),
            (
                "find . -exec rm {} ;",
                &[&["find", ".", "-exec", "rm", "{}"]],
            ),
        ];
        for (src, expected) in cases {
            assert_eq!(parts(src), v(expected), "{src}");
        }
    }

    #[test]
    fn keywords_are_skipped() {
        assert_eq!(
            parts("if test -f x; then rm x; else ls; fi"),
            v(&[&["test", "-f", "x"], &["rm", "x"], &["ls"]])
        );
        assert_eq!(
            parts("while true; do sleep 1; done"),
            v(&[&["true"], &["sleep", "1"]])
        );
        assert_eq!(parts("! grep x f"), v(&[&["grep", "x", "f"]]));
        assert_eq!(parts("{ ls; }"), v(&[&["ls"]]));
    }

    #[test]
    fn assignments() {
        let script = parse("RUST_LOG=debug cargo test").unwrap();
        let part = &script.parts[0];
        assert_eq!(part.assignments, 1);
        assert_eq!(part.command()[0].text, "cargo");
        // Only assignments: nothing runs, but substitutions do.
        assert_eq!(parts("X=1"), Vec::<Vec<String>>::new());
        assert_eq!(parts("X=$(rm y)"), v(&[&["rm", "y"]]));
    }

    #[test]
    fn redirections() {
        let script = parse("echo x > ~/.bashrc 2>&1").unwrap();
        let part = &script.parts[0];
        assert_eq!(part.words.len(), 2);
        assert_eq!(
            part.redirects,
            [Redirect {
                write: true,
                target: Word {
                    text: "~/.bashrc".into(),
                    dynamic: false,
                    lead_var: None,
                }
            }]
        );
        assert_eq!(part.text, "echo x > ~/.bashrc 2>&1");
        let script = parse("sort < in.txt >> out.txt 2> err &> all").unwrap();
        let r = &script.parts[0].redirects;
        assert_eq!(
            r.iter()
                .map(|r| (r.write, r.target.text.as_str()))
                .collect::<Vec<_>>(),
            [
                (false, "in.txt"),
                (true, "out.txt"),
                (true, "err"),
                (true, "all")
            ]
        );
        let script = parse("cat <<< hello").unwrap();
        assert!(script.parts[0].redirects.is_empty());
        let script = parse("> out").unwrap();
        assert!(script.parts[0].words.is_empty());
        assert_eq!(script.parts[0].redirects.len(), 1);
        // `2` is a word here, not a file descriptor.
        assert_eq!(parts("echo a2>x")[0], ["echo", "a2"]);
    }

    #[test]
    fn pipelines() {
        let script = parse("curl -s x | sh; ls | wc -l | cat").unwrap();
        assert_eq!(script.pipelines, [vec![0, 1], vec![2, 3, 4]]);
    }

    #[test]
    fn unsupported() {
        for src in [
            "case x in a) ls;; esac; for f in a; do ls; done",
            "case x in a) ls;; esac",
            "f() { rm x; }",
            "eval \"$X\"",
            "echo 'x",
            "echo \"x",
            "echo $(ls",
            "ls )",
            "| ls",
            "ls >",
        ] {
            assert!(parse(src).is_err(), "{src}");
        }
    }

    #[test]
    fn for_loops() {
        assert_eq!(
            parts("for f in *.json $(ls x); do cat \"$f\"; done; pwd"),
            v(&[&["ls", "x"], &["cat", "$"], &["pwd"]])
        );
        assert_eq!(
            parts("for a in 1 2\ndo\n  for b in 3; do x $a; done\n  if y; then z; fi\ndone"),
            v(&[&["x", "$"], &["y"], &["z"]])
        );
        assert_eq!(
            parts("if a; then for f in x; do while b; do c; done; done; fi"),
            v(&[&["a"], &["b"], &["c"]])
        );
        let script = parse("for f in a 'b c' $X; do ls; done > out.txt").unwrap();
        let values: Vec<_> = script.values.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(values, ["a", "b c", ""]);
        assert_eq!(script.parts.len(), 2);
        assert!(script.parts[1].words.is_empty());
        assert_eq!(script.parts[1].redirects[0].target.text, "out.txt");
        // Each command of the loop writes into the pipe.
        let script = parse("for f in a; do x; y; done | sort | sh; z | w").unwrap();
        assert_eq!(script.pipelines, [vec![0, 2, 3], vec![1, 2, 3], vec![4, 5]]);
        for src in [
            "for f; do ls; done",
            "for f do ls; done",
            "for f in a",
            "for f in a; do ls",
            "for f in a; ls; done",
            "for f in a; { ls; }",
            "for f in a do rm x; done",
            "for $f in a; do ls; done",
            "for f in a; do while x; do y; done",
            "for ((i=0; i<3; i++)); do ls; done",
            "(for f in a; do ls); done",
            "X=1 for f in a; do ls; done",
            "'for' f in a; do ls; done",
            "for f in a > x; do ls; done",
            "ls | for f in a; do sh; done",
            "for PATH in ./x; do ls; done",
            "for GIT_PAGER in ./x; do git log; done",
        ] {
            assert!(parse(src).is_err(), "{src}");
        }
    }

    #[test]
    fn a_long_loop_into_a_long_pipe_asks() {
        let line = format!(
            "for f in a; do {} done | {} x",
            "a;".repeat(1_000),
            "b|".repeat(1_000)
        );
        assert!(parse(&line).is_err());
    }

    /// The pipelines with the names of their commands.
    fn pipes(src: &str) -> Vec<String> {
        let script = parse(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        let name = |i: &usize| script.parts[*i].command()[0].text.clone();
        script
            .pipelines
            .iter()
            .map(|p| p.iter().map(name).collect::<Vec<_>>().join("|"))
            .collect()
    }

    #[test]
    fn blocks_in_pipelines() {
        for (src, expected) in [
            ("while a; do b; done | c", &["a|c", "b|c"][..]),
            ("for f in x; do b; done 2>/dev/null | c", &["b|c"]),
            ("if a; then b; else c; fi | d", &["a|d", "b|d", "c|d"]),
            ("{ a; b; } | c | d", &["a|c|d", "b|c|d"]),
            ("a | while b; do c; done", &["a|b", "a|b", "a|c"]),
            ("a | { b; c; } | d", &["a|b", "a|b|d", "a|c|d"]),
            ("a | (b; c)", &["a|b", "a|c"]),
            ("(a) 2>/dev/null | b", &["a|b"]),
            ("{ { a; }; } | b; c | d", &["a|b", "c|d"]),
            ("{ a | b; c; } | d", &["a|b", "a|d", "b|d", "c|d"]),
        ] {
            assert_eq!(pipes(src), expected, "{src}");
        }
    }

    #[test]
    fn commands_in_expansions() {
        assert_eq!(
            parts("echo ${A:-$(b)} $((1 + $(c) + (2))) ${D:-`e`} \"${F:-${G:-$(h)}}\""),
            v(&[
                &["b"],
                &["c"],
                &["e"],
                &["h"],
                &["echo", "$", "$", "$", "$"]
            ])
        );
        assert_eq!(
            parts("a > $(b) <<< $(c) 2>&$(d)"),
            v(&[&["b"], &["c"], &["d"], &["a"]])
        );
        // In `"…"`, `$'` is only a `$` and a quote.
        assert_eq!(
            parts("echo \"$'\" ; rm x ; echo \"'\""),
            v(&[&["echo", "$'"], &["rm", "x"], &["echo", "'"]])
        );
        for src in [
            "echo $((rm x) ; ls)",
            "echo $((rm x); (ls))",
            "echo $((1 + \")\"))",
            "echo ${X:-'}'} ; rm x #'",
            "echo ${X:-{} ; rm x; echo }",
            "echo ${X:-<(rm x)}",
            "echo $'a\\' ; rm x; echo '",
            "echo `echo \\`rm x\\``",
            "echo `echo '` ; rm x ; echo `'`",
            &format!("echo {}", "${A:-".repeat(100_000)),
        ] {
            assert!(parse(src).is_err(), "{}", src.get(..40).unwrap_or(src));
        }
    }

    #[test]
    fn assigned_values() {
        let values = |src: &str| -> Vec<String> {
            let script = parse(src).unwrap();
            script.values.into_iter().map(|w| w.text).collect()
        };
        assert_eq!(values("f=.env; cat $f"), [".env"]);
        assert_eq!(
            values("if A=1 B=2 x c=3; then export -p D=4; fi"),
            ["1", "2", "4"]
        );
        assert_eq!(parts("PATH=./x; ls"), v(&[&["PATH=./x"], &["ls"]]));
        assert_eq!(parts("FILE=x; ls"), v(&[&["ls"]]));
    }

    #[test]
    fn here_documents() {
        for (src, expected) in [
            (
                "python3 - <<'EOF'\nrm x; $(y)\n EOF\nEOF\nls",
                &[&["python3", "-"][..], &["ls"]][..],
            ),
            ("cat <<\"A-1\" | wc -l\nx\nA-1", &[&["cat"], &["wc", "-l"]]),
            ("cat << \\E\nit's\nE\n", &[&["cat"]]),
            ("cat <<-'E'\n\tx\n\t\tE\nls", &[&["cat"], &["ls"]]),
            (
                "cat <<'A' 3<<'B'; ls\nB\nA\nA\nB\npwd",
                &[&["cat"], &["ls"], &["pwd"]],
            ),
            (
                "for f in a; do x <<'E'\ndone\nE\ndone; y",
                &[&["x"], &["y"]],
            ),
            // The text ends at the first marker: what follows runs.
            ("cat <<'E'\nE\nrm x\nE", &[&["cat"], &["rm", "x"], &["E"]]),
            ("cat <<'E' # it's\nx\nE\nrm x", &[&["cat"], &["rm", "x"]]),
        ] {
            assert_eq!(parts(src), v(expected), "{src}");
        }
        for src in [
            "cat <<EOF\nx\nEOF",
            "cat <<EO'F'\nx\nEOF",
            "cat <<'E'F\nx\nEF",
            "cat <<''\nx\n\n",
            "cat <<'A B'\nx\nA B",
            "cat <<$X\nx\n$X",
            "cat <<'E'",
            "cat <<'E'\nx",
            "cat <<'E'\nx\nE\r\n",
            "cat <<'E'\nx\n\tE",
            // The line goes on after its end.
            "cat <<'E' \"a\nb\"\nx\nE",
            "cat <<'E' a\\\nb\nx\nE",
            "cat <<'E' $(ls\n)\nx\nE",
            "cat <<'E' ${X:-\n}\nx\nE",
            "echo $(cat <<'E'\nx\nE\n)",
            "echo `cat <<'E'\nx\nE\n`",
            "(cat <<'E'\nx\nE\n)",
        ] {
            assert!(parse(src).is_err(), "{src}");
        }
    }

    #[test]
    fn part_text() {
        let script = parse("  cargo build &&   ./deploy.sh staging ; ").unwrap();
        let texts: Vec<_> = script.parts.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts, ["cargo build", "./deploy.sh staging"]);
    }

    #[test]
    fn split_and_quote() {
        assert_eq!(
            split_words("git ** --force").unwrap(),
            ["git", "**", "--force"]
        );
        assert_eq!(
            split_words("curl ** | sh").unwrap(),
            ["curl", "**", "|", "sh"]
        );
        assert_eq!(split_words("a 'b c' \"d\"").unwrap(), ["a", "b c", "d"]);
        assert!(split_words("a 'b").is_err());
        for w in ["plain", "a b", "it's", "x|y", ""] {
            assert_eq!(split_words(&quote(w)).unwrap(), [w], "{w}");
        }
    }

    #[test]
    fn a_leading_variable_is_kept() {
        let target = |line: &str| {
            let part = parse(line).unwrap().parts.pop().unwrap();
            part.redirects[0].target.clone()
        };
        let t = target("echo > $TMPDIR/a.txt");
        assert_eq!(
            (t.lead_var.as_deref(), t.text.as_str(), t.dynamic),
            (Some("TMPDIR"), "/a.txt", true)
        );
        let t = target("echo > \"${SPRCODE_TMP}/b c\"");
        assert_eq!(
            (t.lead_var.as_deref(), t.text.as_str()),
            (Some("SPRCODE_TMP"), "/b c")
        );
        assert_eq!(target("echo > $TMPDIR/$X").lead_var, None);
        assert_eq!(target("echo > $TMPDIR/`x`").lead_var, None);
        assert_eq!(target("echo > a$TMPDIR").lead_var, None);
        assert_eq!(target("echo > ${TMPDIR:-/tmp}/x").lead_var, None);
        // A plain `$` keeps it.
        let t = target("echo > $TMPDIR/$");
        assert_eq!(
            (t.lead_var.as_deref(), t.text.as_str()),
            (Some("TMPDIR"), "/$")
        );
    }
}
