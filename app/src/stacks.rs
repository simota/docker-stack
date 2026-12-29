//! The compose stacks the app has run a command on, at
//! `$XDG_CONFIG_HOME/docker-stack/stacks.toml`. A stack that is down has no container
//! left to read its compose files from, so the app keeps them here to bring it up again.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stack {
    /// The Docker host the stack ran on: the same project name on another daemon is
    /// another stack.
    host: String,
    project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    working_dir: Option<String>,
    config_files: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stacks {
    stack: Vec<Stack>,
}

impl Stacks {
    /// A missing or unreadable file yields none; one that does not parse is moved to
    /// `stacks.toml.invalid` (see [`crate::files::set_aside`]).
    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                crate::files::set_aside(path, &e);
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "failed to read stacks.toml; starting without it");
                Self::default()
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::files::write_atomic(path, &text)
    }

    fn position(&self, host: &str, project: &str) -> Option<usize> {
        self.stack
            .iter()
            .position(|s| s.host == host && s.project == project)
    }

    /// Remembers where the compose files of `labels.project` are, replacing what was
    /// known. A project without files to name (or one read from stdin, `-`) could not be
    /// brought up again, so it is left as it was. Returns whether anything changed.
    pub fn remember(&mut self, host: &str, labels: &engine::ComposeLabels) -> bool {
        if labels.config_files.is_empty() || labels.config_files.iter().any(|f| f == "-") {
            return false;
        }
        let stack = Stack {
            host: host.to_owned(),
            project: labels.project.clone(),
            working_dir: labels.working_dir.clone(),
            config_files: labels.config_files.clone(),
        };
        match self.position(host, &labels.project) {
            Some(i) if self.stack[i] == stack => false,
            Some(i) => {
                self.stack[i] = stack;
                true
            }
            None => {
                self.stack.push(stack);
                true
            }
        }
    }

    /// Returns whether the stack was known.
    pub fn forget(&mut self, host: &str, project: &str) -> bool {
        let known = self.position(host, project);
        if let Some(i) = known {
            self.stack.remove(i);
        }
        known.is_some()
    }

    /// The projects remembered on `host`.
    pub fn projects(&self, host: &str) -> impl Iterator<Item = &str> {
        self.stack
            .iter()
            .filter(move |s| s.host == host)
            .map(|s| s.project.as_str())
    }

    /// What `docker compose` needs to bring `project` up on `host`.
    pub fn labels(&self, host: &str, project: &str) -> Option<engine::ComposeLabels> {
        let s = &self.stack[self.position(host, project)?];
        Some(engine::ComposeLabels {
            project: s.project.clone(),
            service: String::new(),
            working_dir: s.working_dir.clone(),
            config_files: s.config_files.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(project: &str, files: &[&str]) -> engine::ComposeLabels {
        engine::ComposeLabels {
            project: project.into(),
            service: String::new(),
            working_dir: Some("/src/shop".into()),
            config_files: files.iter().map(|f| f.to_string()).collect(),
        }
    }

    #[test]
    fn stacks_are_kept_per_host_and_survive_a_save() {
        let dir = std::env::temp_dir().join(format!("ds-stacks-{}", std::process::id()));
        let file = dir.join("stacks.toml");
        assert_eq!(Stacks::load_from(&file), Stacks::default());

        let mut stacks = Stacks::default();
        let shop = labels("shop", &["/src/my shop/a.yaml", "/src/店/b.yaml"]);
        assert!(stacks.remember("unix:///a", &shop));
        assert!(!stacks.remember("unix:///a", &shop), "nothing new");
        assert!(stacks.remember("tcp://b", &labels("shop", &["/other.yaml"])));
        stacks.save_to(&file).unwrap();

        let mut loaded = Stacks::load_from(&file);
        assert_eq!(loaded, stacks);
        assert_eq!(loaded.labels("unix:///a", "shop"), Some(shop));
        assert!(loaded.forget("unix:///a", "shop"));
        assert!(!loaded.forget("unix:///a", "shop"));
        assert_eq!(loaded.labels("unix:///a", "shop"), None);
        assert_eq!(loaded.projects("tcp://b").collect::<Vec<_>>(), ["shop"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stacks_that_could_not_come_up_again_are_not_remembered() {
        let mut stacks = Stacks::default();
        assert!(!stacks.remember("h", &labels("none", &[])));
        assert!(!stacks.remember("h", &labels("stdin", &["-"])));
        assert_eq!(stacks, Stacks::default());
    }

    #[test]
    fn a_stacks_file_that_does_not_parse_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("ds-stacks-bad-{}", std::process::id()));
        let file = dir.join("stacks.toml");
        crate::files::write_atomic(&file, "[[stack]]\nhost = = 1\n").unwrap();
        assert_eq!(Stacks::load_from(&file), Stacks::default());
        assert_eq!(
            std::fs::read_to_string(dir.join("stacks.toml.invalid")).unwrap(),
            "[[stack]]\nhost = = 1\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
