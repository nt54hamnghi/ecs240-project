use std::io::{self, Write};
use std::path::Path;

use clap::Parser;

use alpha_lang::{analyze, parse};
use cli::{Cli, Command};

mod cli;

fn main() -> color_eyre::Result<()> {
    let args = Cli::parse();
    match args.command {
        Command::Check { path } => check(&path),
        Command::Run { path } => match path {
            Some(path) => run_file(&path),
            None => repl(),
        },
    }
}

fn run() -> color_eyre::Result<()> {
    todo!()
}

fn run_file(path: &Path) -> color_eyre::Result<()> {
    todo!()
}

fn repl() -> color_eyre::Result<()> {
    // TODO: Initialize interpreter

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

        let prog = match parse(input) {
            Ok(prog) => prog,
            Err(err) => {
                eprintln!("{err}");
                continue;
            }
        };

        // TODO: run it
    }

    Ok(())
}

fn check(path: &Path) -> color_eyre::Result<()> {
    // Read the source file
    let source = std::fs::read_to_string(path)?;

    // Collect ast and parsing diagnostic
    let (ast, mut diagnostics) = analyze(&source);

    //TODO: Perform static analysis on the AST and collect diagnostics
    // let analysis_diagnostics = analyzer::analyze(&ast);
    // diagnostics.extend(analysis_diagnostics);

    //TODO: Report diagnostics by printing all errors and return Err

    // Report success
    // println!("No syntax errors found.");

    Ok(())
}
