//! Checks for paths that come from a person or an agent.

use crate::CoreError;

/// True if one step of the path leads to the parent folder. `report..final.png` is a plain name.
fn climbs(raw: &str) -> bool {
    raw.split(['/', '\\']).any(|step| step.trim() == "..")
}

/// The path without spaces around it, refused if it is empty or climbs out with `..`.
pub(crate) fn plain_path<'a>(raw: &'a str, name: &str) -> Result<&'a str, CoreError> {
    let path = raw.trim();
    if path.is_empty() || climbs(path) {
        return Err(CoreError::InvalidParameter(format!(
            "{name} must be non-empty and must not contain '..' as a folder"
        )));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_steps_count_as_the_parent_folder() {
        for fine in ["report..final.png", r"C:\a..b\c.png", "a/..b", "..."] {
            assert!(plain_path(fine, "path").is_ok(), "{fine}");
        }
        for bad in [
            "",
            "  ",
            "..",
            "../a",
            r"C:\a\..\b",
            "a/.. /b",
            r"\\?\C:\a/../b",
        ] {
            assert!(plain_path(bad, "path").is_err(), "{bad}");
        }
    }
}
