pub const ORBIT_PREFIX: &str = "sf:orbit.";

pub fn orbit(name: &str) -> String {
    format!("{ORBIT_PREFIX}{}", name.replace('-', "."))
}

pub fn orbit_name(icon: &str) -> Option<String> {
    icon.strip_prefix(ORBIT_PREFIX)
        .filter(|name| !name.is_empty())
        .map(|name| name.replace('.', "-"))
}

pub fn from_input(icon: &str) -> String {
    icon.strip_prefix("orbit:")
        .map_or_else(|| icon.to_owned(), orbit)
}
