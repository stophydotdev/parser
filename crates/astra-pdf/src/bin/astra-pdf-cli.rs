use std::env;
use std::error::Error;
use std::io::{self, Read};
use std::process::ExitCode;

use astra_pdf::{ExtractOptions, extract};

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let pages = match (args.next(), args.next(), args.next()) {
        (None, None, None) => None,
        (Some(start), Some(end), None) => Some(start.parse()?..=end.parse()?),
        _ => return Err("provide both start and end for a page range".into()),
    };
    let mut pdf = Vec::new();
    io::stdin().lock().read_to_end(&mut pdf)?;

    match extract(&pdf, ExtractOptions { pages }) {
        Ok(document) => {
            serde_json::to_writer(io::stdout().lock(), &document)?;
            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            eprintln!("{error}");
            Ok(ExitCode::from(2))
        }
    }
}
