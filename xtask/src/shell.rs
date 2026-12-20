//! A small shell word splitter for the command parse check. It finds the
//! `mothtrap` commands in one line of a code block.
//!
//! It knows single quotes, double quotes, backslashes, comments, the
//! operators `|`, `||`, `&&` and `;`, the redirections `<`, `>`, `>>` and
//! `2>&1`, and `NAME=value` words before a command. It does not run
//! anything and does not expand `$NAME`.

/// One word or one operator of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(String),
    /// `|`, `||`, `&&`, `;` or `&`: the end of a command.
    Separator,
    /// `<`, `>`, `>>` or `2>`: the next word is a file.
    Redirect,
    /// `2>&1` or `>&2`: a redirection with no file word.
    RedirectFd,
}

/// The `mothtrap` commands in `line`, each as its words with `mothtrap`
/// first. `NAME=value` words and redirections are not in the result.
pub fn invocations(line: &str) -> Result<Vec<Vec<String>>, String> {
    let tokens = tokenize(line)?;
    let mut out = Vec::new();
    for command in tokens.split(|token| *token == Token::Separator) {
        let mut words = Vec::new();
        let mut skip_next = false;
        for token in command {
            match token {
                Token::Redirect => skip_next = true,
                Token::RedirectFd | Token::Separator => {}
                Token::Word(word) => {
                    if std::mem::take(&mut skip_next) {
                        continue;
                    }
                    let assignment = words.is_empty()
                        && word.split_once('=').is_some_and(|(name, _)| {
                            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        });
                    if !assignment {
                        words.push(word.clone());
                    }
                }
            }
        }
        if words.first().is_some_and(|word| word == "mothtrap") {
            out.push(words);
        }
    }
    Ok(out)
}

fn tokenize(line: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars().peekable();
    let finish = |tokens: &mut Vec<Token>, word: &mut String, in_word: &mut bool| {
        if std::mem::take(in_word) {
            tokens.push(Token::Word(std::mem::take(word)));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => finish(&mut tokens, &mut word, &mut in_word),
            '#' if !in_word => break,
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(inner) => word.push(inner),
                        None => return Err("a single quote has no end".to_owned()),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(next @ ('"' | '\\' | '$' | '`')) => word.push(next),
                            Some(next) => {
                                word.push('\\');
                                word.push(next);
                            }
                            None => return Err("a double quote has no end".to_owned()),
                        },
                        Some(inner) => word.push(inner),
                        None => return Err("a double quote has no end".to_owned()),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            '|' | ';' => {
                finish(&mut tokens, &mut word, &mut in_word);
                if c == '|' && chars.peek() == Some(&'|') {
                    chars.next();
                }
                tokens.push(Token::Separator);
            }
            '&' => {
                finish(&mut tokens, &mut word, &mut in_word);
                if chars.peek() == Some(&'&') {
                    chars.next();
                }
                tokens.push(Token::Separator);
            }
            '<' | '>' => {
                // `2>` and `2>&1`: the 2 is the start of the redirection.
                let fd = in_word && word.chars().all(|digit| digit.is_ascii_digit());
                if fd {
                    word.clear();
                    in_word = false;
                } else {
                    finish(&mut tokens, &mut word, &mut in_word);
                }
                if c == '>' && chars.peek() == Some(&'>') {
                    chars.next();
                }
                if chars.peek() == Some(&'&') {
                    chars.next();
                    while chars.peek().is_some_and(char::is_ascii_digit) {
                        chars.next();
                    }
                    tokens.push(Token::RedirectFd);
                } else {
                    tokens.push(Token::Redirect);
                }
            }
            other => {
                in_word = true;
                word.push(other);
            }
        }
    }
    finish(&mut tokens, &mut word, &mut in_word);
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<Vec<String>> {
        invocations(line).expect("a valid line")
    }

    #[test]
    fn a_plain_command_gives_its_words() {
        assert_eq!(
            words("mothtrap issues list --status unresolved"),
            [["mothtrap", "issues", "list", "--status", "unresolved"]]
        );
    }

    #[test]
    fn quotes_keep_the_spaces_and_the_variables() {
        assert_eq!(
            words(r#"mothtrap issues comment 42 --body "Fixed in $SHA, see 'notes'""#),
            [[
                "mothtrap",
                "issues",
                "comment",
                "42",
                "--body",
                "Fixed in $SHA, see 'notes'"
            ]]
        );
        assert_eq!(
            words("mothtrap api GET '/projects?per_page=1'")[0][3],
            "/projects?per_page=1"
        );
    }

    #[test]
    fn pipes_assignments_and_redirections_go_away() {
        assert_eq!(
            words(r#"echo "$MOTHTRAP_TOKEN" | mothtrap auth login --with-token"#),
            [["mothtrap", "auth", "login", "--with-token"]]
        );
        assert_eq!(
            words("MOTHTRAP_URL=https://x.example mothtrap doctor --json 2>&1 > out.json"),
            [["mothtrap", "doctor", "--json"]]
        );
        assert_eq!(
            words("mothtrap auth login --with-token < token.txt && mothtrap auth status"),
            [
                vec!["mothtrap", "auth", "login", "--with-token"],
                vec!["mothtrap", "auth", "status"]
            ]
        );
    }

    #[test]
    fn other_commands_and_comments_give_nothing() {
        assert_eq!(words("npm run build"), Vec::<Vec<String>>::new());
        assert_eq!(words("# mothtrap issues list"), Vec::<Vec<String>>::new());
        assert_eq!(words("mothtrap doctor # check the setup"), [["mothtrap", "doctor"]]);
    }

    #[test]
    fn an_open_quote_is_an_error() {
        assert!(invocations("mothtrap issues comment 1 --body \"no end").is_err());
    }
}
