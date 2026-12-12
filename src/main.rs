use clap::Parser;
use std::io::{self, Write};
use std::path::Path;

use alpha_lang::{analyze, check as ast_check, interpret, parse};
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
    interpret(source)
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
    let source = std::fs::read_to_string(path)?;
    let ast = parse(&source)?;
    let (warnings, errors) = analyze(&ast);

    for warning in warnings.iter() {
        eprintln!("warning: {warning}");
    }

    for warning in ast_check(&ast).iter() {
        eprintln!("warning: {warning}");
    }

    if !errors.is_empty() {
        return Err(errors.into());
    }

    println!("No errors found.");
    Ok(())
}
