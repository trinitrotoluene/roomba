//! Regions as the player reads them.

/// `R14` for the module `idc-14`; a module that ends in no number as it is.
pub fn region(module: &str) -> String {
    let stem = module.trim_end_matches(|character: char| character.is_ascii_digit());
    match module.get(stem.len()..) {
        Some(number) if !number.is_empty() => format!("R{number}"),
        _ => module.to_owned(),
    }
}
