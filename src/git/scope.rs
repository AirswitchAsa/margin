use super::Repo;
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ScopeSpec {
    WorkingTree,
    Range { base: String, target: String },
    MergeBase { base: String, target: String },
}

impl ScopeSpec {
    pub fn parse(expr: Option<&str>) -> Result<ScopeSpec> {
        let Some(expr) = expr else {
            return Ok(ScopeSpec::WorkingTree);
        };
        let side = |s: &str| if s.is_empty() { "HEAD" } else { s }.to_owned();
        let (base, target, merge) = if let Some((a, b)) = expr.split_once("...") {
            (side(a), side(b), true)
        } else if let Some((a, b)) = expr.split_once("..") {
            (side(a), side(b), false)
        } else {
            bail!(
                "unsupported review scope '{expr}': expected A..B or A...B, or no argument for the working tree"
            );
        };
        if base.starts_with('-') || target.starts_with('-') {
            bail!("invalid review scope '{expr}'");
        }
        Ok(if merge {
            ScopeSpec::MergeBase { base, target }
        } else {
            ScopeSpec::Range { base, target }
        })
    }

    pub fn kind(&self) -> &'static str {
        match self {
            ScopeSpec::WorkingTree => "working-tree",
            ScopeSpec::Range { .. } => "range",
            ScopeSpec::MergeBase { .. } => "merge-base",
        }
    }

    pub fn expr(&self) -> Option<String> {
        match self {
            ScopeSpec::WorkingTree => None,
            ScopeSpec::Range { base, target } => Some(format!("{base}..{target}")),
            ScopeSpec::MergeBase { base, target } => Some(format!("{base}...{target}")),
        }
    }

    pub fn label(&self) -> String {
        self.expr()
            .unwrap_or_else(|| "HEAD → working tree".to_owned())
    }

    pub fn base_expr(&self) -> &str {
        match self {
            ScopeSpec::WorkingTree => "HEAD",
            ScopeSpec::Range { base, .. } | ScopeSpec::MergeBase { base, .. } => base,
        }
    }

    pub fn target_expr(&self) -> &str {
        match self {
            ScopeSpec::WorkingTree => "working-tree",
            ScopeSpec::Range { target, .. } | ScopeSpec::MergeBase { target, .. } => target,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    WorkingTree,
    Commit(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub spec: ScopeSpec,
    /// Commit the review is relative to; `None` in a repository without commits.
    pub base_oid: Option<String>,
    /// Tree-ish handed to `git diff`: the base commit, or the empty tree.
    pub base_tree: String,
    pub target: Target,
}

impl Scope {
    pub fn resolve(repo: &Repo, spec: &ScopeSpec) -> Result<Scope> {
        let commit = |rev: &str| {
            repo.commit(rev)
                .ok_or_else(|| anyhow!("invalid revision '{rev}'"))
        };
        match spec {
            ScopeSpec::WorkingTree => {
                let base_oid = repo.commit("HEAD");
                let base_tree = match &base_oid {
                    Some(oid) => oid.clone(),
                    None => repo.empty_tree()?,
                };
                Ok(Scope {
                    spec: spec.clone(),
                    base_oid,
                    base_tree,
                    target: Target::WorkingTree,
                })
            }
            ScopeSpec::Range { base, target } => {
                let base = commit(base)?;
                Ok(Scope {
                    spec: spec.clone(),
                    base_tree: base.clone(),
                    base_oid: Some(base),
                    target: Target::Commit(commit(target)?),
                })
            }
            ScopeSpec::MergeBase { base, target } => {
                let a = commit(base)?;
                let b = commit(target)?;
                let out = repo
                    .git(["merge-base", &a, &b])
                    .map_err(|_| anyhow!("no merge base between '{base}' and '{target}'"))?;
                let merge_base = String::from_utf8_lossy(&out).trim().to_owned();
                Ok(Scope {
                    spec: spec.clone(),
                    base_tree: merge_base.clone(),
                    base_oid: Some(merge_base),
                    target: Target::Commit(b),
                })
            }
        }
    }

    pub fn target_oid(&self) -> Option<&str> {
        match &self.target {
            Target::WorkingTree => None,
            Target::Commit(oid) => Some(oid),
        }
    }

    pub fn is_working_tree(&self) -> bool {
        self.target == Target::WorkingTree
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scope_expressions() {
        assert_eq!(ScopeSpec::parse(None).unwrap(), ScopeSpec::WorkingTree);
        assert_eq!(
            ScopeSpec::parse(Some("main...HEAD")).unwrap(),
            ScopeSpec::MergeBase {
                base: "main".into(),
                target: "HEAD".into()
            }
        );
        assert_eq!(
            ScopeSpec::parse(Some("HEAD~1..")).unwrap(),
            ScopeSpec::Range {
                base: "HEAD~1".into(),
                target: "HEAD".into()
            }
        );
        assert!(ScopeSpec::parse(Some("main")).is_err());
        assert!(ScopeSpec::parse(Some("--output=x..HEAD")).is_err());
    }
}
