use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use sorane_font::{Coverage, FontFace, subset_woff2};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// TTF or OTF source font.
    #[arg(long)]
    font: PathBuf,
    /// Rendered UTF-8 HTML page.
    #[arg(long)]
    html: PathBuf,
    /// Name for the generated CSS @font-face rule.
    #[arg(long)]
    family: String,
    /// Destination for the new WOFF2 file.
    #[arg(long, short)]
    output: PathBuf,
    /// URL of the WOFF2 file in the CSS. Defaults to the output filename.
    #[arg(long)]
    url: Option<String>,
    #[arg(long, default_value_t = 400)]
    weight: u16,
    /// Upper weight for a variable font.
    #[arg(long)]
    max_weight: Option<u16>,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sorane-font: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let url = cli
        .url
        .as_deref()
        .or_else(|| cli.output.file_name().and_then(|name| name.to_str()))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "pass --url for this output path",
            )
        })?;
    let css = FontFace {
        family: &cli.family,
        url,
        weight: cli.weight..=cli.max_weight.unwrap_or(cli.weight),
    }
    .to_css()?;
    let coverage = Coverage::from_html(&fs::read_to_string(cli.html)?);
    let output = subset_woff2(&fs::read(cli.font)?, &coverage)?;
    File::create_new(&cli.output)?.write_all(&output.woff2)?;
    io::stdout().lock().write_all(css.as_bytes())?;
    if !output.missing_characters.is_empty() || !output.missing_variation_sequences.is_empty() {
        eprintln!(
            "sorane-font: input font has no mapping for {} characters and {} variation sequences",
            output.missing_characters.len(),
            output.missing_variation_sequences.len()
        );
    }
    Ok(())
}
