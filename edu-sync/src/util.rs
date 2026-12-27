use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    mem,
    path::PathBuf,
    sync::OnceLock,
};

use directories::ProjectDirs;
use regex::{NoExpand, Regex};

pub fn project_dirs() -> &'static ProjectDirs {
    static PROJECT_DIRS: OnceLock<ProjectDirs> = OnceLock::new();

    PROJECT_DIRS.get_or_init(|| {
        ProjectDirs::from("org", "Edu Sync", "Edu Sync")
            .expect("no valid home directory path could be retrieved from the operating system")
    })
}

const MAX_PATH_COMPONENT_LEN: usize = 255;

fn truncate_to_char_boundary(s: &str, max_len: usize) -> &str {
    if s.len() <= max_len {
        return s;
    }

    let mut end = max_len;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn truncate_os_str(s: &OsStr, max_len: usize) -> &OsStr {
    if s.as_encoded_bytes().len() <= max_len {
        return s;
    }

    match s.to_str() {
        Some(s) => OsStr::new(truncate_to_char_boundary(s, max_len)),
        None => s,
    }
}

pub fn shared_http() -> reqwest::Client {
    static SHARED: OnceLock<reqwest::Client> = OnceLock::new();

    SHARED.get_or_init(reqwest::Client::new).clone()
}

// From https://github.com/rust-lang/rust/blob/1.78.0/library/std/src/path.rs#L342-L364
fn split_file_at_dot(file: &OsStr) -> (&OsStr, Option<&OsStr>) {
    let slice = file.as_encoded_bytes();
    if slice == b".." {
        return (file, None);
    }

    // The unsafety here stems from converting between &OsStr and &[u8]
    // and back. This is safe to do because (1) we only look at ASCII
    // contents of the encoding and (2) new &OsStr values are produced
    // only from ASCII-bounded slices of existing &OsStr values.
    let i = match slice[1..].iter().position(|b| *b == b'.') {
        Some(i) => i + 1,
        None => return (file, None),
    };
    let before = &slice[..i];
    let after = &slice[i + 1..];
    unsafe {
        (
            OsStr::from_encoded_bytes_unchecked(before),
            Some(OsStr::from_encoded_bytes_unchecked(after)),
        )
    }
}

pub trait PathBufExt {
    fn push_file_name_suffix(&mut self, path: impl AsRef<OsStr>);

    fn push_file_prefix_suffix(&mut self, path: impl AsRef<OsStr>);
}

impl PathBufExt for PathBuf {
    fn push_file_name_suffix(&mut self, suffix: impl AsRef<OsStr>) {
        let suffix = suffix.as_ref();
        if let Some(file_name) = self.file_name() {
            let max_len = MAX_PATH_COMPONENT_LEN.saturating_sub(suffix.as_encoded_bytes().len());
            let truncated = truncate_os_str(file_name, max_len).to_os_string();
            if truncated != file_name {
                self.set_file_name(truncated);
            }
            let mut path = mem::take(self).into_os_string();
            path.push(suffix);
            *self = path.into();
        }
    }

    fn push_file_prefix_suffix(&mut self, suffix: impl AsRef<OsStr>) {
        let suffix = suffix.as_ref();
        if let Some(file_name) = self.file_name() {
            let (before, after) = split_file_at_dot(file_name);
            let suffix_len = suffix.as_encoded_bytes().len();
            let after_len = after.map_or(0, |after| after.as_encoded_bytes().len() + 1);
            let max_before = MAX_PATH_COMPONENT_LEN.saturating_sub(suffix_len + after_len);
            let mut file_name: OsString = truncate_os_str(before, max_before).to_os_string();
            file_name.push(suffix);
            if let Some(after) = after {
                file_name.push(".");
                file_name.push(after);
            }
            self.set_file_name(file_name);
        }
    }
}

pub fn sanitize_path_component(path_component: &str) -> Cow<'_, str> {
    static RE: OnceLock<Regex> = OnceLock::new();

    let sanitized = RE
        .get_or_init(|| Regex::new(r#"["*/:<>?\\|]|^\.\.??$"#).unwrap())
        .replace_all(path_component, NoExpand("_"));
    match sanitized {
        Cow::Borrowed(sanitized) => {
            Cow::Borrowed(truncate_to_char_boundary(sanitized, MAX_PATH_COMPONENT_LEN))
        }
        Cow::Owned(sanitized) => {
            Cow::Owned(truncate_to_char_boundary(&sanitized, MAX_PATH_COMPONENT_LEN).to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_test() {
        assert_eq!(sanitize_path_component(r"/a//b/\c\\d\"), "_a__b__c__d_");
        assert_eq!(sanitize_path_component(".a.b."), ".a.b.");
        assert_eq!(sanitize_path_component("."), "_");
        assert_eq!(sanitize_path_component(".."), "_");
        assert_eq!(sanitize_path_component("..."), "...");
        assert_eq!(
            sanitize_path_component(r#"0"1*2/3:4<5>6?7\8|9"#),
            "0_1_2_3_4_5_6_7_8_9"
        );
        assert_eq!(sanitize_path_component(r#"a**<>b"#), "a____b");
    }

    #[test]
    fn push_extension_test() {
        let mut path = PathBuf::from("foo.rs");
        path.push_file_name_suffix(".txt");
        assert_eq!(path, PathBuf::from("foo.rs.txt"));

        let mut path = PathBuf::from("foo");
        path.push_file_name_suffix(".txt");
        assert_eq!(path, PathBuf::from("foo.txt"));
    }

    #[test]
    fn push_prefix_suffix_test() {
        let mut path = PathBuf::from("foo");
        path.push_file_prefix_suffix("-1");
        assert_eq!(path, PathBuf::from("foo-1"));

        let mut path = PathBuf::from("foo.rs");
        path.push_file_prefix_suffix("-1");
        assert_eq!(path, PathBuf::from("foo-1.rs"));

        let mut path = PathBuf::from("foo.tar.gz");
        path.push_file_prefix_suffix("-1");
        assert_eq!(path, PathBuf::from("foo-1.tar.gz"));
    }

    #[test]
    fn sanitize_long_path_component_test() {
        let long_name = format!(
            "2829137 {}",
            "Ditton, Hartmut, und Pia Akkaya. 2022. ".repeat(20)
        );
        assert!(long_name.len() > 255);

        let sanitized = sanitize_path_component(&long_name);
        assert!(sanitized.len() <= 255);
        assert!(long_name.starts_with(sanitized.as_ref()));

        let test_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("sanitize-long-path-component-test");
        let module_path = test_root.join(sanitized.as_ref());
        std::fs::create_dir_all(&module_path).unwrap();
        std::fs::write(module_path.join("file.pdf"), b"test").unwrap();
        std::fs::remove_dir_all(&test_root).unwrap();
    }

    #[test]
    fn sanitize_long_multibyte_path_component_test() {
        let long_name = "\u{e4}".repeat(200);
        let sanitized = sanitize_path_component(&long_name);
        assert_eq!(sanitized.len(), 254);
        assert_eq!(sanitized.chars().count(), 127);
    }

    #[test]
    fn push_extension_long_test() {
        let mut path = PathBuf::from("a".repeat(300));
        path.push_file_name_suffix(".tmp");
        let file_name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(file_name.len(), 255);
        assert!(file_name.ends_with(".tmp"));
    }

    #[test]
    fn push_prefix_suffix_long_test() {
        let mut path = PathBuf::from(format!("{}.pdf", "a".repeat(300)));
        path.push_file_prefix_suffix("_new-0");
        let file_name = path.file_name().unwrap().to_str().unwrap();
        assert!(file_name.len() <= 255);
        assert!(file_name.ends_with("_new-0.pdf"));
    }
}
