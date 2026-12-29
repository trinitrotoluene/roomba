//! What is new in this version. It comes with the program, so that nobody else can write it.

pub(super) const CHANGES: &str = include_str!("../../../../CHANGELOG.md");

/// Empty if there is nothing worth telling.
pub fn of(version: &str) -> Vec<String> {
    read(CHANGES, version)
}

fn read(changes: &str, version: &str) -> Vec<String> {
    let mut news: Vec<String> = Vec::new();
    let lines = changes.lines().map(str::trim);
    let after = lines.skip_while(|line| line.strip_prefix("## ") != Some(version));
    for line in after.skip(1).take_while(|line| !line.starts_with("## ")) {
        if let Some(item) = line.strip_prefix("- ") {
            news.push(item.to_owned());
        } else if let Some(last) = news.last_mut().filter(|_| !line.is_empty()) {
            // The formatter breaks long lines.
            last.push(' ');
            last.push_str(line);
        }
    }
    news
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_of_its_own_version_alone() {
        let changes = "# New\n\n## 1.10.0\n\n- Later\n\n## 1.1.0\n\n- One that\n  goes on\n- Two\n\n## 1.0.0\n\n- Old\n";
        assert_eq!(read(changes, "1.1.0"), ["One that goes on", "Two"]);
        assert!(read(changes, "1.1").is_empty());
    }
}
