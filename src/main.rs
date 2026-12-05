use std::path::Path;

use clap::Parser;

use crate::cli::{Cli, Command};

use ecs240_lecture3::parser;

use std::io::{self, Write};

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

        let bytes_read = io::stdin().read_line(&mut input)?;

        if bytes_read == 0 {
            break;
        }

        // Remove leading and trailing white space
        let input = input.trim();

        // TODO: Check exit condition
        if input == "exit" {
            break;
        }

        if input.is_empty() {
            continue;
        }

        // TODO: Evaluate input
        match parser::parse(input) {
            Ok(ast) => {
                // TODO: Perform static analysis
                // TODO: Report diagnostic
                // TODO: Skip execution if errors occur
                // TODO: Execute the AST
                // TODO: Print results
            }

            Err(error) => {
                eprintln!("{error}");
            }
        }

        Ok(())
    }
}

fn check(path: &Path) -> color_eyre::Result<()> {
    // Read the source file
    let source = std::fs::read_to_string(path)?;

    // Collect ast and parsing diagnostic
    let (ast, mut diagnostics) = parser::analyze(&source);

    //TODO: Perform static analysis on the AST and collect diagnostics
    // let analysis_diagnostics = analyzer::analyze(&ast);
    // diagnostics.extend(analysis_diagnostics);

    //TODO: Report diagnostics by printing all errors and return Err

    // Report success
    // println!("No syntax errors found.");

    Ok(())
}
