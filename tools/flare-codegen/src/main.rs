use flare_codegen::{
    Error, Result,
    application::{commands::CommandHandler, queries::QueryHandler},
    domain::ModuleSpec,
    infrastructure::Workspace,
};
use std::path::PathBuf;
fn run() -> Result<()> {
    let mut root = std::env::current_dir()?;
    let mut spec: Option<PathBuf> = None;
    let mut write = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--spec" => {
                spec = Some(
                    args.next()
                        .ok_or_else(|| Error("--spec requires a file".into()))?
                        .into(),
                )
            }
            "--root" => {
                root = args
                    .next()
                    .ok_or_else(|| Error("--root requires a directory".into()))?
                    .into()
            }
            "--write" => write = true,
            "--help" | "-h" => {
                println!(
                    "flare-codegen --spec module.json [--root PROJECT] [--write]\nPreview by default. No database/network access. Existing modules are never overwritten."
                );
                return Ok(());
            }
            _ => return Err(Error(format!("Unknown argument: {arg}"))),
        }
    }
    let path = spec.ok_or_else(|| Error("Pass --spec module.json; use --help for usage".into()))?;
    let spec: ModuleSpec = ModuleSpec::from_json(&std::fs::read_to_string(path)?)?;
    let workspace = Workspace::new(root)?;
    let plan = QueryHandler(workspace.clone()).preview(&spec)?;
    for path in plan.files().keys() {
        println!(
            "{} {path}",
            if plan.is_update(path) {
                "UPDATE"
            } else {
                "CREATE"
            }
        );
    }
    if write {
        CommandHandler(workspace).generate(plan)?;
        println!(
            "Generated. Next: cargo check --workspace (records the crate in Cargo.lock), make contract (route snapshot, permission catalog and constants, Management contract), then make check and make test; review the diff. A database initialized before this module needs a fresh initialize."
        );
    } else {
        println!("Preview only. Pass --write to apply.");
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("Generation failed: {error}");
        std::process::exit(2);
    }
}
