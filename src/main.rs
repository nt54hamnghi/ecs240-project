use std::io::{self, Write};
use std::path::Path;
use alpha_lang::checker::AstChecker;
use clap::Parser;

use alpha_lang::{analyze, interpret, parse};
use cli::{Cli, Command};

mod cli;

fn main() -> color_eyre::Result<()> {
    let show_debug_details = cfg!(debug_assertions);
    color_eyre::config::HookBuilder::new()
        .display_location_section(show_debug_details)
        .display_env_section(show_debug_details)
        .install()?;

    let args = Cli::parse();
    match args.command {
        Command::Check { path } => check(&path),
        Command::Run { path } => match path {
            Some(path) => run_file(&path),
            None => repl(),
        },
    }
}

fn run(source: &str) -> color_eyre::Result<()> {
    let prog = parse(source)?;
    // interpret(prog)
    todo!()
}

fn run_file(path: &Path) -> color_eyre::Result<()> {
    let source = std::fs::read_to_string(path)?;
    run(&source)
}

fn repl() -> color_eyre::Result<()> {
    loop {
        // Every line starts with a ">>>", this might stay in the buffer
        print!(">>> ");
        // Fource the buffer output to appear on the terminal immediately
        io::stdout().flush()?;

        let mut input = String::new();
        let nbytes = io::stdin().read_line(&mut input)?;
        if nbytes == 0 {
            // `nbytes == 0` indicates EOF, so we'll break on EOF.
            // Ctrl-D also signals EOF, so we can terminate the REPL with it.
            break;
        }

        // Remove leading and trailing white space
        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        if let Err(err) = run(input) {
            eprintln!("{err:?}");
            continue;
        }
    }

    Ok(())
}

fn check(path: &Path) -> color_eyre::Result<()> {
    // Read the source file
    let source = std::fs::read_to_string(path)?;

    // Collect ast and parsing diagnostic
    let ast = parse(&source)?;
    let (warns, errors) = analyze(&ast);

    let mut checker = AstChecker::new();
    checker.check_program(&ast);

    // Print diagnostics
    for diagnostic in checker.diagnostics() {
        println!("{}", diagnostic);
    }

    let has_errors = checker.diagnostics().iter().any(|d| d.is_error());

    if has_errors {
        Err(color_eyre::eyre::eyre!("Errors found during checking."))
    } else {
        println!("No errors found during checking.");
        Ok(())
    }
}
