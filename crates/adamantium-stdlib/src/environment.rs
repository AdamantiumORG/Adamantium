//! Read-only access to the host environment.

pub fn get(name: &str) -> crate::Result<Option<String>> {
    std::env::var_os(name)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| crate::Error::new("environment.get", "value contains invalid UTF-8"))
        })
        .transpose()
}

pub fn get_os(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name)
}

pub fn exists(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

pub fn current_directory() -> crate::Result<String> {
    std::env::current_dir()
        .map_err(|error| crate::Error::new("environment.current_directory", error))?
        .into_os_string()
        .into_string()
        .map_err(|_| {
            crate::Error::new(
                "environment.current_directory",
                "path contains invalid UTF-8",
            )
        })
}
