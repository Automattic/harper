use anyhow::anyhow;
use std::path::{Component, PathBuf};

use tower_lsp_server::{UriExt, lsp_types::Uri};

/// Rewrites a path to a filename using the same conventions as
/// [Neovim's undo-files](https://neovim.io/doc/user/options.html#'undodir').
pub fn fileify_path(uri: &Uri) -> anyhow::Result<PathBuf> {
    let mut rewritten = String::new();

    // We assume all URLs are local files and have a base.
    for seg in uri
        .to_file_path()
        .ok_or_else(|| anyhow!("Unable to convert URI to file path."))?
        .components()
    {
        if !matches!(seg, Component::RootDir) {
            let part = seg.as_os_str().to_string_lossy();
            if matches!(seg, Component::Prefix(_)) {
                rewritten.push_str(&part.replace([':', '\\'], "%"));
            } else {
                rewritten.push_str(&part);
            }
            rewritten.push('%');
        }
    }

    Ok(rewritten.into())
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use std::path::PathBuf;
    use std::str::FromStr;

    use super::fileify_path;
    use tower_lsp_server::lsp_types::Uri;

    #[test]
    #[cfg(windows)]
    fn drive_letter_uri_is_joined_under_base() {
        let uri = Uri::from_str("file:///C:/this/is/my/file/path.ext").unwrap();
        let fileified = fileify_path(&uri).unwrap();

        assert_eq!(fileified.to_string_lossy(), "C%%this%is%my%file%path.ext%");
        assert!(
            PathBuf::from(r"C:\ignored_lints")
                .join(&fileified)
                .to_string_lossy()
                .starts_with(r"C:\ignored_lints\"),
            "drive prefix must not discard the base path"
        );
    }

    #[test]
    #[cfg(windows)]
    fn percent_encoded_drive_letter_uri_is_joined_under_base() {
        let uri = Uri::from_str("file:///C%3A/this/is/my/file/path.ext").unwrap();
        let fileified = fileify_path(&uri).unwrap();

        assert_eq!(fileified.to_string_lossy(), "C%%this%is%my%file%path.ext%");
        assert!(
            PathBuf::from(r"C:\ignored_lints")
                .join(&fileified)
                .to_string_lossy()
                .starts_with(r"C:\ignored_lints\"),
            "drive prefix must not discard the base path"
        );
    }

    #[test]
    #[cfg(windows)]
    fn lowercase_drive_letter_uri_is_joined_under_base() {
        let uri = Uri::from_str("file:///c:/this/is/my/file/path.ext").unwrap();
        let fileified = fileify_path(&uri).unwrap();

        assert_eq!(fileified.to_string_lossy(), "c%%this%is%my%file%path.ext%");
        assert!(
            PathBuf::from(r"C:\ignored_lints")
                .join(&fileified)
                .to_string_lossy()
                .starts_with(r"C:\ignored_lints\"),
            "drive prefix must not discard the base path"
        );
    }
}
