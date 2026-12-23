use ferralk::{WalkOptions, Walker};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let found = Walker::new(".")
        .include("**/*.{rs,toml}")?
        .respect_git_ignore(true)
        .options(
            WalkOptions::default()
                .files_only(true)
                .skip_hidden(true)
                .sort(true),
        )
        .collect()?;

    for entry in found.entries() {
        println!("{}", entry.path().display());
    }
    for error in found.errors() {
        eprintln!("{error}");
    }
    Ok(())
}
