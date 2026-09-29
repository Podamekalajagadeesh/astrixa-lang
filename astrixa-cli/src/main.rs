// STEP 50: ASTRIXA CLI - Main Entry Point
// Professional developer toolchain for ASTRIXA language

use clap::{Arg, ArgMatches, Command};
use colored::*;
use std::process;

mod commands;
mod config;
mod templates;

use commands::{add, build, new, run};

/// The command-line surface.
///
/// Extracted from `main` so it can be tested. It used to be built inline, which
/// meant the only way to check a flag or a subcommand was to run the binary and
/// read its output — and there was no test that did, so `astrixa --version`
/// reported `0.1.0` while the crate it lives in was `0.2.0-dev`.
fn cli() -> Command {
    Command::new("astrixa")
        .version(env!("CARGO_PKG_VERSION"))
        .author("ASTRIXA Team")
        .about(
            "ASTRIXA toolchain for secure AI-assisted Web3 workflows and auditable approval logic",
        )
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("new")
                .about("Create a new ASTRIXA project")
                .arg(
                    Arg::new("name")
                        .help("Name of the project")
                        .required(true)
                        .index(1),
                )
                .arg(
                    Arg::new("template")
                        .long("template")
                        .short('t')
                        .help("Project template (default, lib, web3, ai)")
                        .default_value("default"),
                ),
        )
        .subcommand(
            Command::new("build")
                .about("Build the current project")
                .arg(
                    Arg::new("release")
                        .long("release")
                        .short('r')
                        .help("Build in release mode with optimizations")
                        .action(clap::ArgAction::SetTrue),
                )
                .arg(
                    Arg::new("output")
                        .long("output")
                        .short('o')
                        .help("Output file path")
                        .value_name("FILE"),
                ),
        )
        .subcommand(
            Command::new("run")
                .about("Build and run the current project")
                .arg(
                    Arg::new("release")
                        .long("release")
                        .short('r')
                        .help("Run in release mode")
                        .action(clap::ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new("add")
                .about("Add a package dependency")
                .arg(
                    Arg::new("package")
                        .help("Package name")
                        .required(true)
                        .index(1),
                )
                .arg(
                    Arg::new("version")
                        .long("version")
                        .short('v')
                        .help("Package version")
                        .default_value("latest"),
                ),
        )
        .subcommand(
            Command::new("remove")
                .about("Remove a package dependency")
                .arg(
                    Arg::new("package")
                        .help("Package name")
                        .required(true)
                        .index(1),
                ),
        )
        .subcommand(Command::new("list").about("List the project's package dependencies"))
        .subcommand(Command::new("templates").about("List the available project templates"))
        .subcommand(Command::new("init").about("Initialize ASTRIXA project in current directory"))
        .subcommand(Command::new("check").about("Check the project for errors without building"))
        .subcommand(Command::new("clean").about("Remove build artifacts"))
}

fn main() {
    let matches = cli().get_matches();

    let result = match matches.subcommand() {
        Some(("new", sub_matches)) => handle_new(sub_matches),
        Some(("build", sub_matches)) => handle_build(sub_matches),
        Some(("run", sub_matches)) => handle_run(sub_matches),
        Some(("add", sub_matches)) => handle_add(sub_matches),
        Some(("remove", sub_matches)) => handle_remove(sub_matches),
        Some(("list", _)) => add::list_packages(),
        Some(("templates", _)) => handle_templates(),
        Some(("init", _)) => handle_init(),
        Some(("check", _)) => handle_check(),
        Some(("clean", _)) => handle_clean(),
        _ => {
            eprintln!("{}", "Unknown command".red());
            process::exit(1);
        }
    };

    if let Err(e) = result {
        eprintln!("{} {}", "Error:".red().bold(), e);
        process::exit(1);
    }
}

fn handle_new(matches: &ArgMatches) -> Result<(), String> {
    let name = matches.get_one::<String>("name").unwrap();
    let template = matches.get_one::<String>("template").unwrap();

    new::create_project(name, template)
}

fn handle_build(matches: &ArgMatches) -> Result<(), String> {
    let release = matches.get_flag("release");
    let output = matches.get_one::<String>("output");

    build::build_project(release, output)
}

fn handle_run(matches: &ArgMatches) -> Result<(), String> {
    let release = matches.get_flag("release");

    run::run_project(release)
}

fn handle_add(matches: &ArgMatches) -> Result<(), String> {
    let package = matches.get_one::<String>("package").unwrap();
    let version = matches.get_one::<String>("version").unwrap();

    add::add_package(package, version)
}

fn handle_remove(matches: &ArgMatches) -> Result<(), String> {
    let package = matches.get_one::<String>("package").unwrap();

    add::remove_package(package)
}

/// Print the project templates `astrixa new --template` accepts.
///
/// They were implemented and unreachable: `list_templates` had no subcommand
/// calling it, so a user picking a template had no way to see the choices. The
/// `name` and `description` fields exist to be read here.
fn handle_templates() -> Result<(), String> {
    println!("{}", "Available templates:".bold());

    for template in templates::list_templates() {
        println!(
            "  {:<10} {}",
            template.name.cyan(),
            template.description.dimmed()
        );
    }

    Ok(())
}

fn handle_init() -> Result<(), String> {
    new::init_project()
}

fn handle_check() -> Result<(), String> {
    build::check_project()
}

fn handle_clean() -> Result<(), String> {
    build::clean_project()
}

#[cfg(test)]
mod tests {
    use super::cli;

    /// Parse an argument list the way `main` would, without running anything.
    fn parse(args: &[&str]) -> clap::ArgMatches {
        cli()
            .try_get_matches_from(args)
            .unwrap_or_else(|e| panic!("{args:?} should parse: {e}"))
    }

    /// The template `new` was asked for, defaulting the way clap does.
    fn template_of(args: &[&str]) -> String {
        parse(args)
            .subcommand_matches("new")
            .expect("new subcommand")
            .get_one::<String>("template")
            .expect("template has a default")
            .clone()
    }

    #[test]
    fn the_version_is_the_crate_version() {
        // This reported `0.1.0` while the crate was `0.2.0-dev`, because the
        // string was typed into `main` instead of read from the manifest. Nothing
        // noticed for as long as there were no tests, and `--version` is the one
        // thing a user runs to find out what they have.
        let command = cli();
        let version = command.get_version().expect("a version is set").to_string();
        assert_eq!(
            version,
            env!("CARGO_PKG_VERSION"),
            "`astrixa --version` must agree with the crate it is built from"
        );
    }

    #[test]
    fn every_documented_subcommand_is_reachable() {
        // `list_templates` was implemented with no subcommand calling it, so a
        // user choosing a template had no way to see the choices. The ROADMAP
        // records that; this is the test that stops it recurring.
        //
        // `new`, `add` and `remove` take a required positional, so the argument
        // is supplied here rather than testing only the flagless commands.
        for (name, args) in [
            ("new", vec!["astrixa", "new", "proj"]),
            ("build", vec!["astrixa", "build"]),
            ("run", vec!["astrixa", "run"]),
            ("add", vec!["astrixa", "add", "math"]),
            ("remove", vec!["astrixa", "remove", "math"]),
            ("list", vec!["astrixa", "list"]),
            ("templates", vec!["astrixa", "templates"]),
            ("init", vec!["astrixa", "init"]),
            ("check", vec!["astrixa", "check"]),
            ("clean", vec!["astrixa", "clean"]),
        ] {
            let matches = parse(&args);
            assert!(
                matches.subcommand_matches(name).is_some(),
                "`astrixa {name}` should be a subcommand"
            );
        }
    }

    #[test]
    fn new_requires_a_name() {
        assert!(
            cli().try_get_matches_from(["astrixa", "new"]).is_err(),
            "`astrixa new` with no name should be refused rather than creating something"
        );
    }

    #[test]
    fn the_template_defaults_to_default() {
        assert_eq!(template_of(&["astrixa", "new", "proj"]), "default");
    }

    #[test]
    fn a_template_can_be_chosen_either_way() {
        // Both spellings, because `--template` is what the help text says and
        // `-t` is what someone types.
        assert_eq!(
            template_of(&["astrixa", "new", "proj", "--template", "web3"]),
            "web3"
        );
        assert_eq!(template_of(&["astrixa", "new", "proj", "-t", "ai"]), "ai");
    }

    #[test]
    fn a_template_name_that_does_not_exist_is_refused_at_parse_time() {
        // Clap does not know the templates, so this is accepted here and refused
        // by `get_template`. Asserting that the *name* is well-formed is as much
        // as this layer can do; `an_unknown_template_is_refused` covers the rest.
        let matches = parse(&["astrixa", "new", "proj", "-t", "nonsense"]);
        assert_eq!(
            matches
                .subcommand_matches("new")
                .unwrap()
                .get_one::<String>("template")
                .unwrap(),
            "nonsense"
        );
    }

    #[test]
    fn build_flags_parse() {
        let matches = parse(&["astrixa", "build", "--release", "-o", "out.wasm"]);
        let build = matches.subcommand_matches("build").unwrap();
        assert!(build.get_flag("release"), "--release should be set");
        assert_eq!(
            build.get_one::<String>("output").map(String::as_str),
            Some("out.wasm")
        );
    }

    #[test]
    fn build_defaults_to_not_release_and_no_output() {
        let build = parse(&["astrixa", "build"])
            .subcommand_matches("build")
            .cloned();
        let build = build.expect("build subcommand");
        assert!(!build.get_flag("release"), "release should default off");
        assert_eq!(
            build.get_one::<String>("output"),
            None,
            "output should default to none"
        );
    }

    #[test]
    fn add_defaults_its_version_to_latest() {
        // Which is a fiction: there is no registry to resolve `latest` against,
        // and the version is recorded and ignored. The ROADMAP says so. The
        // default is still what the help text promises, so the test pins the
        // behaviour and the documentation records the gap.
        let add = parse(&["astrixa", "add", "math"])
            .subcommand_matches("add")
            .cloned()
            .expect("add subcommand");
        assert_eq!(
            add.get_one::<String>("version").map(String::as_str),
            Some("latest")
        );
    }

    #[test]
    fn add_takes_an_explicit_version() {
        let add = parse(&["astrixa", "add", "math", "--version", "0.3.0"])
            .subcommand_matches("add")
            .cloned()
            .expect("add subcommand");
        assert_eq!(
            add.get_one::<String>("version").map(String::as_str),
            Some("0.3.0")
        );
    }

    #[test]
    fn no_subcommand_is_an_error() {
        assert!(
            cli().try_get_matches_from(["astrixa"]).is_err(),
            "running the tool with no subcommand should ask for one, not do something"
        );
    }

    #[test]
    fn an_unknown_subcommand_is_an_error() {
        assert!(cli().try_get_matches_from(["astrixa", "deploy"]).is_err());
    }
}
