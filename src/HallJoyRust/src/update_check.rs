//! Read the description of the latest published release. No network access here.
use serde_json::Value;

/// GitHub projects whose releases are offered. The newest version wins, and
/// the first project if both published the same one.
pub const REPOSITORIES: [&str; 2] = ["PashOK7/HallJoy", "d9911/HallJoy"];
/// Largest accepted response, in bytes.
pub const RESPONSE_LIMIT: usize = 1024 * 1024;
/// Largest accepted program, in bytes.
const PROGRAM_LIMIT: u64 = 128 * 1024 * 1024;
/// Longest release title shown in the window, in characters.
const TITLE_LIMIT: usize = 160;

/// Missing parts are zero, so 1.7.1 and 1.7.1.0 are the same version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u16; 4]);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = [0; 4];
        let mut count = 0;
        for part in text.split('.') {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) { return None; }
            *parts.get_mut(count)? = part.parse().ok()?;
            count += 1;
        }
        (count >= 3).then_some(Self(parts))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c, d] = self.0;
        write!(f, "{a}.{b}.{c}")?;
        if d != 0 { write!(f, ".{d}")?; }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// One of `REPOSITORIES`.
    pub repository: &'static str,
    pub title: String,
    /// Built from the checked tag. A link in the response is never opened.
    pub page: String,
    /// `None` if the release does not describe the wanted file exactly.
    pub program: Option<Program>,
}

/// The program or package file of a release and what it must look like after download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Built from the checked tag, like `Release::page`.
    pub url: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Latest,
    Available(Release),
    /// The project exists but has not published a stable release.
    NoRelease,
    Failed,
}

pub fn request_url(repository: &str) -> String {
    format!("https://api.github.com/repos/{repository}/releases/latest")
}

fn sha256(digest: &str) -> Option<[u8; 32]> {
    let hex = digest.strip_prefix("sha256:").filter(|hex| hex.len() == 64 && hex.is_ascii())?;
    let mut sum = [0; 32];
    for (byte, pair) in sum.iter_mut().zip(hex.as_bytes().chunks(2)) {
        let digit = |c: u8| char::from(c).to_digit(16);
        *byte = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(sum)
}

fn program(repository: &str, name: &str, json: &Value, tag: &str) -> Option<Program> {
    let named = |asset: &&Value| asset.get("name").and_then(Value::as_str) == Some(name);
    let mut files = json.get("assets")?.as_array()?.iter().filter(named);
    let file = files.next()?;
    if files.next().is_some() { return None; }
    let size = file.get("size")?.as_u64().filter(|size| (1..=PROGRAM_LIMIT).contains(size))?;
    Some(Program {
        url: format!("https://github.com/{repository}/releases/download/{tag}/{name}"),
        size,
        sha256: sha256(file.get("digest")?.as_str()?)?,
    })
}

fn release(repository: &'static str, name: &str, body: &[u8]) -> Option<Release> {
    let json: Value = serde_json::from_slice(body).ok()?;
    if json.get("draft")?.as_bool()? || json.get("prerelease")?.as_bool()? { return None; }
    let tag = json.get("tag_name")?.as_str()?;
    let version = Version::parse(tag.strip_prefix('v')?)?;
    let title = json.get("name").and_then(Value::as_str).unwrap_or_default();
    Some(Release {
        version,
        repository,
        title: title.split_whitespace().collect::<Vec<_>>().join(" ")
            .chars().filter(|c| !c.is_control()).take(TITLE_LIMIT).collect(),
        page: format!("https://github.com/{repository}/releases/tag/{tag}"),
        program: program(repository, name, &json, tag),
    })
}

/// Compare a completed HTTP response with the running version. `name` is the
/// release file that suits this copy of HallJoy.
pub fn evaluate(repository: &'static str, name: &str, current: &str, status: u16, body: &[u8]) -> Outcome {
    if status == 404 { return Outcome::NoRelease; }
    if status != 200 || body.len() > RESPONSE_LIMIT { return Outcome::Failed; }
    match (Version::parse(current), release(repository, name, body)) {
        (Some(current), Some(found)) if found.version > current => Outcome::Available(found),
        (Some(_), Some(_)) => Outcome::Latest,
        _ => Outcome::Failed,
    }
}

/// One answer for all projects. A project that could not be read is only
/// ignored if another one has something newer to offer.
pub fn newest(outcomes: impl IntoIterator<Item = Outcome>) -> Outcome {
    let rank = |outcome: &Outcome| match outcome {
        Outcome::NoRelease => 0,
        Outcome::Latest => 1,
        Outcome::Failed => 2,
        Outcome::Available(_) => 3,
    };
    outcomes.into_iter().reduce(|best, next| match (&best, &next) {
        (Outcome::Available(a), Outcome::Available(b)) if b.version > a.version => next,
        _ if rank(&next) > rank(&best) => next,
        _ => best,
    }).unwrap_or(Outcome::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPOSITORY: &str = REPOSITORIES[0];
    fn evaluate(current: &str, status: u16, body: &[u8]) -> Outcome {
        super::evaluate(REPOSITORY, "HallJoy.exe", current, status, body)
    }

    #[test]
    fn the_newest_release_of_both_projects_is_offered() {
        let found = |project: usize, tag: &str| super::evaluate(REPOSITORIES[project], "HallJoy.exe", "1.7.1.0", 200, &body(tag, ""));
        let source = |outcomes: [Outcome; 2]| match newest(outcomes) {
            Outcome::Available(release) => (release.repository, release.version.to_string()),
            other => panic!("{other:?}"),
        };
        assert_eq!(source([found(0, "v1.8.0"), found(1, "v1.9.0")]), (REPOSITORIES[1], "1.9.0".into()));
        assert_eq!(source([found(0, "v1.9.0"), found(1, "v1.8.0")]), (REPOSITORIES[0], "1.9.0".into()));
        assert_eq!(source([found(0, "v1.8.0"), found(1, "v1.8.0")]), (REPOSITORIES[0], "1.8.0".into()));
        assert_eq!(source([Outcome::Failed, found(1, "v1.8.0")]).0, REPOSITORIES[1]);
        assert_eq!(newest([found(0, "v1.7.1"), Outcome::NoRelease]), Outcome::Latest);
        assert_eq!(newest([found(0, "v1.7.1"), Outcome::Failed]), Outcome::Failed);
        assert_eq!(newest([Outcome::NoRelease, Outcome::NoRelease]), Outcome::NoRelease);
    }

    fn body(tag: &str, extra: &str) -> Vec<u8> {
        format!(r#"{{"tag_name":"{tag}","name":"v1.8.0:\n new\u0007 release","draft":false,"prerelease":false,
            "html_url":"https://example.com/evil"{extra}}}"#).into_bytes()
    }

    #[test]
    fn only_a_newer_stable_release_is_offered() {
        let check = |tag: &str| evaluate("1.7.1.0", 200, &body(tag, ""));
        for tag in ["v1.6.19.1", "v1.7.1", "v1.7.1.0"] { assert_eq!(check(tag), Outcome::Latest, "{tag}"); }
        for tag in ["v1.7.1.1", "v1.7.2", "v1.10.0", "v2.0.0"] {
            let Outcome::Available(found) = check(tag) else { panic!("{tag}") };
            assert_eq!(found.page, format!("https://github.com/{REPOSITORY}/releases/tag/{tag}"));
            assert_eq!(found.title, "v1.8.0: new release");
        }
        assert_eq!(Version::parse("1.10.0").unwrap().to_string(), "1.10.0");
        assert_eq!(Version::parse("1.6.19.1").unwrap().to_string(), "1.6.19.1");
    }

    #[test]
    fn program_needs_one_file_with_a_size_and_a_sha256() {
        let sum = "0f".repeat(32);
        let program = |assets: String| {
            let Outcome::Available(found) = evaluate("1.7.1.0", 200, &body("v1.8.0", &format!(r#","assets":[{assets}]"#)))
                else { panic!("no release") };
            found.program
        };
        let file = |name: &str, size: &str, digest: &str| format!(
            r#"{{"name":"{name}","size":{size},"digest":"{digest}","browser_download_url":"https://example.com/x"}}"#);
        let good = file("HallJoy.exe", "100", &format!("sha256:{sum}"));
        let found = program(format!("{},{good}", file("LICENSE", "1", ""))).unwrap();
        assert_eq!((found.size, found.sha256), (100, [15; 32]));
        assert_eq!(found.url, format!("https://github.com/{REPOSITORY}/releases/download/v1.8.0/HallJoy.exe"));
        for assets in [String::new(), format!("{good},{good}"),
            file("HallJoy.exe", "0", &format!("sha256:{sum}")), file("HallJoy.exe", "1e12", &format!("sha256:{sum}")),
            file("HallJoy.exe", "100", &sum), file("HallJoy.exe", "100", "sha256:00"),
            file("HallJoy.exe", "100", &format!("sha256:{}", "zz".repeat(32))), file("halljoy.exe", "100", &format!("sha256:{sum}"))]
        {
            assert_eq!(program(assets.clone()), None, "{assets}");
        }
    }

    #[test]
    fn damaged_or_unexpected_responses_never_offer_an_update() {
        for tag in ["", "2.0.0", "v2", "v2.0", "v2.0.0-beta", "v2.0.0/../../x", "v2.0.0.0.0", "v99999.0.0", "v+2.0.0"] {
            assert_eq!(evaluate("1.7.1.0", 200, &body(tag, "")), Outcome::Failed, "{tag}");
        }
        let newer = body("v2.0.0", "");
        for extra in [r#","draft":true"#, r#","prerelease":true"#, r#","draft":"no""#] {
            assert_eq!(evaluate("1.7.1.0", 200, &body("v2.0.0", extra)), Outcome::Failed);
        }
        assert_eq!(evaluate("1.7.1.0", 200, &newer[..newer.len() - 4]), Outcome::Failed);
        assert_eq!(evaluate("1.7.1.0", 200, b"<html>sign in</html>"), Outcome::Failed);
        assert_eq!(evaluate("1.7.1.0", 200, &vec![b' '; RESPONSE_LIMIT + 1]), Outcome::Failed);
        assert_eq!(evaluate("development", 200, &newer), Outcome::Failed);
        for status in [0, 301, 403, 429, 500] { assert_eq!(evaluate("1.7.1.0", status, &newer), Outcome::Failed); }
        assert_eq!(evaluate("1.7.1.0", 404, b"{}"), Outcome::NoRelease);
    }
}
