//! Publish a release batch, then tag and release it.

use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::git;
use crate::index::{self, Index};
use crate::order;
use crate::rattle;
use crate::scope::Scope;
use crate::workspace::{Ceiling, PathDependency, Workspace};

const VISIBLE_TIMEOUT: Duration = Duration::from_secs(600);
const POLL_MAX: Duration = Duration::from_secs(30);

pub struct Options<'a> {
    pub manifest: Option<&'a Path>,
    pub index: &'a Index,
    pub commit: Option<&'a str>,
    pub batch: &'a [String],
    pub archive: Option<&'a Path>,
    pub dry_run: bool,
    pub no_check: bool,
    pub max: Option<Ceiling>,
}

pub fn publish(options: Options<'_>) -> Result<()> {
    let here = Workspace::load(options.manifest)?;
    let root = git::toplevel(&here.root)?;
    let relative = crate::workspace::strip_prefix(&here.root, &root)
        .context("the workspace is outside its repository")?
        .to_path_buf();
    let commit = git::commit(&root, options.commit.unwrap_or("HEAD"))?;
    let clean = git::git(&root, &["status", "--porcelain"])?.is_empty();
    let checkout = if clean && git::commit(&root, "HEAD")? == commit {
        None
    } else {
        Some(git::Checkout::worktree(&root, &commit)?)
    };
    let manifest = checkout.as_ref().map_or_else(
        || here.root.join("Cargo.toml"),
        |it| it.dir().join(&relative).join("Cargo.toml"),
    );
    let workspace = Workspace::load(Some(&manifest))?;
    let plan = crate::plan::plan(
        Some(&manifest),
        options.index,
        &Scope::Workspace,
        crate::api::Checks::All,
    )?;
    plan.check(!options.no_check, options.max)?;

    let explicit = parse_batch(&workspace, options.batch)?;
    let wanted: BTreeMap<String, Version> = if explicit.is_empty() {
        plan.crates
            .iter()
            .filter(|it| it.published.as_deref() != Some(it.next.as_str()))
            .map(|it| {
                Version::parse(&it.next)
                    .map(|version| (it.name.clone(), version))
                    .with_context(|| format!("{}'s plan version", it.name))
            })
            .collect::<Result<_>>()?
    } else {
        explicit
    };
    if wanted.is_empty() {
        eprintln!("nothing to publish at {commit}");
        return Ok(());
    }
    if let Some(archive) = options.archive {
        ensure!(
            wanted.len() == 1,
            "--archive supplies one crate archive and one NAME@VERSION"
        );
        ensure!(
            archive.is_file(),
            "archive {} does not exist",
            archive.display()
        );
    }
    let _materialized = rattle::materialize(&workspace)?;

    let mut entries = BTreeMap::new();
    for krate in workspace.crates.iter().filter(|it| it.publish) {
        entries.insert(krate.name.clone(), options.index.versions(&krate.name)?);
    }
    let ships = |name: &str| {
        wanted.contains_key(name) && !entries[name].iter().any(|e| e.vers == wanted[name])
    };
    let published = |dep: &PathDependency| {
        index::matching(&entries[&dep.package], &dep.req, &dep.features).is_some()
    };
    let mut steps = Vec::new();
    for krate in order::order(&workspace, ships, published)? {
        if let Some(version) = wanted.get(&krate.name) {
            steps.push(Step {
                name: krate.name.clone(),
                version: version.clone(),
                uploaded: entries[&krate.name].iter().any(|e| e.vers == *version),
                first: entries[&krate.name].is_empty(),
                tagged: local_tag(&root, &tag(&krate.name, version), &commit)?,
                release: false,
            });
        }
    }

    if options.dry_run {
        for step in &steps {
            println!(
                "{} {}{}{}",
                step.name,
                step.version,
                if step.uploaded {
                    " (already indexed)"
                } else {
                    ""
                },
                if step.tagged { " (already tagged)" } else { "" },
            );
        }
        return Ok(());
    }

    let oidc = Oidc::from_env();
    let registry = if steps.iter().any(|step| !step.uploaded) {
        Some(Registry::new(options.index, oidc.as_ref())?)
    } else {
        None
    };
    for step in &mut steps {
        step.release = github_release_exists(&root, &workspace, &tag(&step.name, &step.version))?;
    }
    let trust = steps
        .iter()
        .find(|step| step.first && !step.release)
        .map(|step| {
            TrustedPublisher::from_env(
                options.index,
                oidc.as_ref(),
                &tag(&step.name, &step.version),
            )
        })
        .transpose()?;

    for step in &steps {
        let release_tag = tag(&step.name, &step.version);
        if !step.uploaded {
            let registry = registry.as_ref().context("registry setup was skipped")?;
            let (token, revoke) = registry.token(step.first)?;
            let uploaded = if let Some(archive) = options.archive {
                upload_archive(&registry.api, archive, &token)
            } else {
                cargo_publish(
                    &manifest,
                    &workspace.target_dir,
                    &step.name,
                    &registry.url,
                    &token,
                )
            };
            let revoked = if revoke {
                registry.revoke(&token)
            } else {
                Ok(())
            };
            uploaded.and(revoked)?;
            wait_visible(options.index, &step.name, &step.version)?;
        }
        if !step.tagged {
            push_tag(&root, &release_tag, &commit)?;
        }
        if step.first && !step.release {
            trust
                .as_ref()
                .context("trusted publisher setup was skipped")?
                .register(&step.name)?;
        }
        if !step.release {
            create_github_release(&root, &workspace, &release_tag, &step.version)?;
        }
    }
    Ok(())
}

struct Step {
    name: String,
    version: Version,
    uploaded: bool,
    first: bool,
    tagged: bool,
    release: bool,
}

fn parse_batch(workspace: &Workspace, batch: &[String]) -> Result<BTreeMap<String, Version>> {
    let mut out = BTreeMap::new();
    for value in batch {
        let (name, version) = value
            .split_once('@')
            .with_context(|| format!("{value} is not NAME@VERSION"))?;
        let version = Version::parse(version).with_context(|| format!("{value}'s version"))?;
        let krate = workspace
            .get(name)
            .filter(|it| it.publish)
            .with_context(|| format!("{name} is not a published workspace crate"))?;
        ensure!(
            krate.version == version,
            "{name} is at {}, not {version}",
            krate.version
        );
        ensure!(
            out.insert(name.to_owned(), version).is_none(),
            "{name} appears more than once in the publish batch"
        );
    }
    Ok(out)
}

fn tag(name: &str, version: &Version) -> String {
    format!("{name}-v{version}")
}

/// Whether `tag` exists locally, and whether it points at the release commit.
fn local_tag(root: &Path, tag: &str, commit: &str) -> Result<bool> {
    match git::git(
        root,
        &[
            "rev-parse",
            "-q",
            "--verify",
            &format!("refs/tags/{tag}^{{commit}}"),
        ],
    ) {
        Ok(found) => {
            ensure!(
                found.trim() == commit,
                "tag {tag} points at {}, not release commit {commit}",
                found.trim()
            );
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

fn push_tag(root: &Path, tag: &str, commit: &str) -> Result<()> {
    if let Some(found) = remote_tag(root, tag)? {
        ensure!(
            found == commit,
            "remote tag {tag} points at {found}, not release commit {commit}"
        );
        return Ok(());
    }
    let result = git::git(
        root,
        &["push", "origin", &format!("{commit}:refs/tags/{tag}")],
    );
    if let Err(error) = result
        && remote_tag(root, tag)?.as_deref() != Some(commit)
    {
        return Err(error).with_context(|| format!("pushing tag {tag}"));
    }
    Ok(())
}

fn remote_tag(root: &Path, tag: &str) -> Result<Option<String>> {
    let output = git::git(
        root,
        &["ls-remote", "--tags", "origin", &format!("refs/tags/{tag}")],
    )?;
    Ok(output
        .lines()
        .find_map(|line| line.split_once('\t').map(|(sha, _)| sha.to_owned())))
}

fn cargo_publish(
    manifest: &Path,
    target: &Path,
    name: &str,
    index_url: &str,
    token: &str,
) -> Result<()> {
    let mut cargo =
        crate::toolchain::cargo(manifest.parent().context("Cargo.toml has no parent")?)?;
    cargo
        .args([
            "publish",
            "--locked",
            "--allow-dirty",
            "-p",
            name,
            "--manifest-path",
        ])
        .arg(manifest)
        .env("CARGO_TARGET_DIR", target)
        .stdout(Stdio::from(std::io::stderr()));
    if index_url.trim_end_matches('/') == index::CRATES_IO.trim_end_matches('/') {
        cargo.env("CARGO_REGISTRY_TOKEN", token);
    } else {
        cargo
            .args(["--registry", "snek-release"])
            .env(
                "CARGO_REGISTRIES_SNEK_RELEASE_INDEX",
                format!("sparse+{}", index_url.trim_end_matches('/')),
            )
            .env("CARGO_REGISTRIES_SNEK_RELEASE_TOKEN", token)
            .env_remove("CARGO_REGISTRY_TOKEN");
    }
    let status = cargo.status().context("running cargo publish")?;
    ensure!(status.success(), "cargo publish {name} failed: {status}");
    Ok(())
}

fn wait_visible(index: &Index, name: &str, version: &Version) -> Result<()> {
    let start = Instant::now();
    let mut pause = Duration::from_secs(1);
    loop {
        if index.versions(name)?.iter().any(|it| &it.vers == version) {
            return Ok(());
        }
        ensure!(
            start.elapsed() < VISIBLE_TIMEOUT,
            "{name} {version} was uploaded but is not visible in the sparse index after {VISIBLE_TIMEOUT:?}; rerun publish to resume"
        );
        std::thread::sleep(pause);
        pause = (pause * 2).min(POLL_MAX);
    }
}

fn upload_archive(api: &str, archive: &Path, token: &str) -> Result<()> {
    let url = format!("{}/api/v1/crates/new", api.trim_end_matches('/'));
    let status = Command::new("curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https,http",
            "-X",
            "PUT",
            "-H",
        ])
        .arg(format!("Authorization: Bearer {token}"))
        .args(["-F"])
        .arg(format!("crate=@{}", archive.display()))
        .arg(&url)
        .status()
        .context("running curl for archive upload")?;
    ensure!(
        status.success(),
        "uploading {} failed: {status}",
        archive.display()
    );
    Ok(())
}

fn repository(root: &Path, workspace: &Workspace) -> Result<String> {
    workspace
        .config
        .repository
        .clone()
        .or_else(|| remote_repository(root).ok())
        .context("GitHub Release needs repository in the root snek.toml or an origin GitHub remote")
}

fn github_release_exists(root: &Path, workspace: &Workspace, tag: &str) -> Result<bool> {
    let repository = repository(root, workspace)?;
    let status = Command::new("gh")
        .args(["release", "view", tag, "--repo", &repository])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("running gh release view")?;
    Ok(status.success())
}

fn create_github_release(
    root: &Path,
    workspace: &Workspace,
    tag: &str,
    version: &Version,
) -> Result<()> {
    let repository = repository(root, workspace)?;
    let status = Command::new("gh")
        .args(["release", "create", tag, "--repo", &repository, "--title"])
        .arg(format!("{tag} ({version})"))
        .arg("--generate-notes")
        .status()
        .context("running gh release create")?;
    ensure!(
        status.success(),
        "creating GitHub Release {tag} failed: {status}"
    );
    Ok(())
}

fn remote_repository(root: &Path) -> Result<String> {
    let url = git::git(root, &["remote", "get-url", "origin"])?;
    let url = url.trim().trim_end_matches(".git");
    let path = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .context("origin is not a GitHub remote")?;
    ensure!(
        path.split('/').count() == 2,
        "origin does not name owner/repository"
    );
    Ok(path.to_owned())
}

struct Registry<'a> {
    url: String,
    api: String,
    oidc: Option<&'a Oidc>,
}

impl<'a> Registry<'a> {
    fn new(index: &Index, oidc: Option<&'a Oidc>) -> Result<Self> {
        let url = index
            .url()
            .context("publishing needs an http(s) index, not a directory")?
            .to_owned();
        let api = index
            .api()
            .context("the index's config.json names no api to publish to")?
            .to_owned();
        Ok(Self { url, api, oidc })
    }

    fn token(&self, first: bool) -> Result<(String, bool)> {
        if first {
            return Ok((
                std::env::var("CARGO_REGISTRY_TOKEN")
                    .context("a crate's first release needs CARGO_REGISTRY_TOKEN")?,
                false,
            ));
        }
        let oidc = self.oidc.context(
            "publishing an existing crate needs GitHub Actions OIDC (`permissions: id-token: write`)",
        )?;
        Ok((self.exchange(oidc)?, true))
    }

    fn exchange(&self, oidc: &Oidc) -> Result<String> {
        let jwt = oidc.token(&self.api)?;
        let (status, body) = request(
            "POST",
            &format!(
                "{}/api/v1/trusted_publishing/tokens",
                self.api.trim_end_matches('/')
            ),
            &["Content-Type: application/json"],
            Some(&json!({ "jwt": jwt }).to_string()),
        )?;
        ensure!(
            status == 200,
            "the registry refused a Trusted Publishing token: HTTP {status}: {body}"
        );
        #[derive(Deserialize)]
        struct Token {
            token: String,
        }
        Ok(serde_json::from_str::<Token>(&body)
            .context("parsing the Trusted Publishing token")?
            .token)
    }

    fn revoke(&self, token: &str) -> Result<()> {
        let (status, body) = request(
            "DELETE",
            &format!(
                "{}/api/v1/trusted_publishing/tokens",
                self.api.trim_end_matches('/')
            ),
            &[&format!("Authorization: Bearer {token}")],
            None,
        )?;
        ensure!(
            (200..300).contains(&status),
            "revoking the Trusted Publishing token: HTTP {status}: {body}"
        );
        Ok(())
    }
}

struct Oidc {
    url: String,
    bearer: String,
}

impl Oidc {
    fn from_env() -> Option<Self> {
        Some(Self {
            url: std::env::var("ACTIONS_ID_TOKEN_REQUEST_URL")
                .ok()
                .filter(|url| !url.is_empty())?,
            bearer: std::env::var("ACTIONS_ID_TOKEN_REQUEST_TOKEN").ok()?,
        })
    }

    fn token(&self, api: &str) -> Result<String> {
        let audience = api
            .split_once("://")
            .map_or(api, |(_, rest)| rest)
            .split(['/', ':'])
            .next()
            .unwrap_or_default();
        let separator = if self.url.contains('?') { '&' } else { '?' };
        let (status, body) = request(
            "GET",
            &format!("{}{separator}audience={audience}", self.url),
            &[&format!("Authorization: Bearer {}", self.bearer)],
            None,
        )?;
        ensure!(
            status == 200,
            "GitHub refused an OIDC token: HTTP {status}: {body}"
        );
        #[derive(Deserialize)]
        struct Token {
            value: String,
        }
        Ok(serde_json::from_str::<Token>(&body)
            .context("parsing the OIDC token")?
            .value)
    }
}

struct TrustedPublisher {
    api: String,
    token: String,
    owner: String,
    repo: String,
    workflow: String,
    environment: Option<String>,
}

impl TrustedPublisher {
    fn from_env(index: &Index, oidc: Option<&Oidc>, tag: &str) -> Result<Self> {
        let what = format!("registering {tag}'s trusted publisher, as a crate's first release,");
        let api = index
            .api()
            .context("the index's config.json names no api")?
            .to_owned();
        let token = std::env::var("CARGO_REGISTRY_TOKEN")
            .with_context(|| format!("{what} needs CARGO_REGISTRY_TOKEN"))?;
        let repository = std::env::var("GITHUB_REPOSITORY")
            .with_context(|| format!("{what} needs GITHUB_REPOSITORY (owner/name)"))?;
        let (owner, repo) = repository
            .split_once('/')
            .with_context(|| format!("GITHUB_REPOSITORY {repository} is not owner/name"))?;
        let reference = std::env::var("GITHUB_WORKFLOW_REF")
            .with_context(|| format!("{what} needs GITHUB_WORKFLOW_REF"))?;
        let workflow = reference
            .split('@')
            .next()
            .and_then(|path| path.rsplit('/').next())
            .filter(|file| !file.is_empty())
            .with_context(|| format!("GITHUB_WORKFLOW_REF {reference} names no workflow file"))?;
        let oidc = oidc.with_context(|| {
            format!(
                "{what} needs GitHub Actions OIDC (`permissions: id-token: write`) to learn the job's environment"
            )
        })?;
        let claims = claims(&oidc.token(&api)?)?;
        let environment = match &claims["environment"] {
            Value::Null => None,
            Value::String(name) => Some(name.clone()),
            other => bail!("the OIDC token's environment claim is {other}, not a name"),
        };
        Ok(Self {
            api,
            token,
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            workflow: workflow.to_owned(),
            environment,
        })
    }

    fn url(&self) -> String {
        format!(
            "{}/api/v1/trusted_publishing/github_configs",
            self.api.trim_end_matches('/')
        )
    }

    fn registered(&self, name: &str) -> Result<bool> {
        let (status, body) = request(
            "GET",
            &format!("{}?crate={name}", self.url()),
            &[&format!("Authorization: {}", self.token)],
            None,
        )?;
        ensure!(
            status == 200,
            "listing {name}'s trusted publishers: HTTP {status}: {body}"
        );
        let configs: Value = serde_json::from_str(&body).context("parsing trusted publishers")?;
        let Some(configs) = configs["github_configs"].as_array() else {
            bail!("listing {name}'s trusted publishers returned no github_configs")
        };
        Ok(configs.iter().any(|config| {
            config["repository_owner"]
                .as_str()
                .is_some_and(|owner| owner.eq_ignore_ascii_case(&self.owner))
                && config["repository_name"]
                    .as_str()
                    .is_some_and(|repo| repo.eq_ignore_ascii_case(&self.repo))
                && config["workflow_filename"] == self.workflow.as_str()
                && config["environment"].as_str() == self.environment.as_deref()
        }))
    }

    fn register(&self, name: &str) -> Result<()> {
        if self.registered(name)? {
            return Ok(());
        }
        let (status, body) = request(
            "POST",
            &self.url(),
            &[
                &format!("Authorization: {}", self.token),
                "Content-Type: application/json",
            ],
            Some(
                &json!({
                    "github_config": {
                        "crate": name,
                        "repository_owner": self.owner,
                        "repository_name": self.repo,
                        "workflow_filename": self.workflow,
                        "environment": self.environment,
                    }
                })
                .to_string(),
            ),
        )?;
        ensure!(
            (200..300).contains(&status),
            "registering {name}'s trusted publisher: HTTP {status}: {body}"
        );
        Ok(())
    }
}

fn claims(jwt: &str) -> Result<Value> {
    let payload = jwt
        .split('.')
        .nth(1)
        .context("the OIDC token is not a JWT")?;
    let payload = base64url(payload).context("decoding the OIDC token's claims")?;
    serde_json::from_slice(&payload).context("parsing the OIDC token's claims")
}

fn base64url(text: &str) -> Result<Vec<u8>> {
    let (mut bytes, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for byte in text.bytes() {
        let sextet = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => bail!("{:?} is not base64url", byte as char),
        };
        acc = (acc << 6 | u32::from(sextet)) & 0xfff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((acc >> bits) as u8);
        }
    }
    ensure!(
        bits < 6,
        "base64url text of impossible length {}",
        text.len()
    );
    Ok(bytes)
}

fn request(method: &str, url: &str, headers: &[&str], body: Option<&str>) -> Result<(u16, String)> {
    ensure!(
        url.starts_with("https://") || url.starts_with("http://"),
        "unsupported URL {url}"
    );
    let mut curl = Command::new("curl");
    curl.args([
        "--disable",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https,http",
        "--request",
        method,
    ]);
    for header in headers {
        curl.args(["--header", header]);
    }
    if let Some(body) = body {
        curl.args(["--data", body]);
    }
    let output = curl
        .args(["--write-out", "\\n%{http_code}", "--url", url])
        .output()
        .context("running curl")?;
    ensure!(
        output.status.success(),
        "curl request failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let output = String::from_utf8(output.stdout).context("curl returned non-UTF-8")?;
    let (body, status) = output
        .rsplit_once('\n')
        .context("curl returned no HTTP status")?;
    Ok((
        status
            .trim()
            .parse()
            .with_context(|| format!("curl returned invalid HTTP status {status:?}"))?,
        body.to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::base64url;

    #[test]
    fn base64url_decodes_every_length() {
        assert_eq!(base64url("").unwrap(), b"");
        assert_eq!(base64url("Zg").unwrap(), b"f");
        assert_eq!(base64url("Zm8").unwrap(), b"fo");
        assert_eq!(base64url("Zm9v").unwrap(), b"foo");
        assert_eq!(base64url("-__8").unwrap(), [0xfb, 0xff, 0xfc]);
        assert!(base64url("Zm9vY").is_err());
        assert!(base64url("Zm9v+").is_err());
    }
}
