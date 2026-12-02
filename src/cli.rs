//! Argument parsing: `gif`, `gif <words…>`, `-v` / `--version`.

/// What the process should do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Print the version and exit before any config or requirement check.
    Version,
    /// Show the home screen (the library).
    Home,
    /// Skip the home screen and search these words immediately.
    Search(String),
}

/// Parses the app's own arguments (excluding tooling flags, see `rune::extra_args`).
pub fn parse<I, S>(args: I) -> Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_string())
        .collect();

    if args.iter().any(|arg| arg == "-v" || arg == "--version") {
        return Command::Version;
    }

    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| !arg.is_empty())
        .collect();

    if words.is_empty() {
        Command::Home
    } else {
        Command::Search(words.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, parse};

    #[test]
    fn version_flags() {
        assert_eq!(parse(["-v"]), Command::Version);
        assert_eq!(parse(["--version"]), Command::Version);
        assert_eq!(parse(["--version", "-v"]), Command::Version);
    }

    #[test]
    fn no_args_is_home() {
        assert_eq!(parse(Vec::<String>::new()), Command::Home);
    }

    #[test]
    fn words_join_into_a_query() {
        assert_eq!(
            parse(["cats", "and", "dogs"]),
            Command::Search("cats and dogs".to_string())
        );
    }
}
