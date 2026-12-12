const ADJECTIVES: [&str; 16] = [
    "Amber", "Brisk", "Calm", "Clever", "Cosmic", "Crimson", "Gentle", "Golden", "Lucky", "Misty",
    "Nimble", "Quiet", "Rapid", "Silver", "Sunny", "Wild",
];

const NOUNS: [&str; 16] = [
    "Badger", "Comet", "Falcon", "Fern", "Harbor", "Lantern", "Maple", "Meadow", "Otter", "Pebble",
    "River", "Robin", "Summit", "Tiger", "Willow", "Zephyr",
];

pub(crate) fn random(seed: u128, taken: impl Fn(&str) -> bool) -> String {
    let count = ADJECTIVES.len() * NOUNS.len();
    let start = usize::try_from(seed % count as u128).unwrap_or_default();
    let pair = |index: usize| {
        let index = (start + index) % count;
        format!(
            "{} {}",
            ADJECTIVES[index / NOUNS.len()],
            NOUNS[index % NOUNS.len()]
        )
    };
    (0..count)
        .map(pair)
        .find(|name| !taken(name))
        .unwrap_or_else(|| {
            let base = pair(0);
            (2..=u32::MAX)
                .map(|number| format!("{base} {number}"))
                .find(|name| !taken(name))
                .unwrap_or(base)
        })
}

#[cfg(test)]
mod tests {
    use super::random;

    #[test]
    fn a_new_name_never_repeats_one_in_use() {
        let mut taken = Vec::new();
        for _ in 0..300 {
            let name = random(7, |name| taken.iter().any(|used: &String| used == name));
            assert!(!taken.contains(&name), "{name} repeats");
            taken.push(name);
        }
    }
}
