//! 3D models from library.io, fetched with the person's own Autodesk sign-in.
//!
//! The person signs in on Autodesk's page in a window of its own; this program
//! never sees the password. It then asks library.io for models the way that
//! website does, using the session the sign-in left behind. Models are kept on
//! this computer, so each one is fetched only once.

use crate::xml::Node;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SERVER: &str = "https://api.library.io";
const SITE: &str = "https://library.io";
const TENANT: &str = "123D-Circuits";

/// Development builds can be pointed at a stand-in server for testing.
fn stand_in() -> Option<String> {
    cfg!(debug_assertions).then(|| std::env::var("COPPERLINE_LIBRARY_SERVER").ok()).flatten()
}

pub fn server() -> String {
    stand_in().unwrap_or_else(|| SERVER.into())
}

pub fn site() -> String {
    stand_in().unwrap_or_else(|| SITE.into())
}

/// The sign-in page, returning to library.io when done, as the website asks.
pub fn login_url() -> String {
    format!("{}/{TENANT}/actions/login?tenant=circuits&redirect={}/checkLoginSuccess?/id-username/libraries", server(), site())
}

/// A 3D package some part on the board names.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: String,
    pub version: String,
    pub name: String,
}

impl Package {
    fn from_urn(urn: &str, name: &str) -> Option<Package> {
        let (id, version) = urn.strip_prefix("urn:adsk.eagle:package:")?.split_once('/')?;
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        (digits(id) && digits(version)).then(|| Package { id: id.into(), version: version.into(), name: name.into() })
    }

    pub fn file(&self, cache: &Path) -> PathBuf {
        cache.join(format!("{}-{}.step", self.id, self.version))
    }

    /// Whether library.io has already said it holds no model for this package.
    pub fn without_model(&self, cache: &Path) -> bool {
        std::fs::read_to_string(cache.join(format!("{}-{}.json", self.id, self.version)))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .is_some_and(|record| record.get("assetId").is_none())
    }
}

/// The 3D package of one placed part: what the part itself records, else the
/// one its library lists for that footprint.
pub fn package_of(brd: &Node, element: &Node) -> Option<Package> {
    let footprint = element.s("package");
    if let Some(p) = Package::from_urn(element.s("package3d_urn"), footprint) {
        return Some(p);
    }
    let library = brd
        .list("libraries")
        .iter()
        .find(|l| l.s("name") == element.s("library") && l.s("urn") == element.s("library_urn"))?;
    library
        .list("packages3d")
        .iter()
        .filter(|p| p.s("type") == "model")
        .find(|p| p.list("packageinstances").iter().any(|i| i.s("name") == footprint))
        .and_then(|p| Package::from_urn(p.s("urn"), footprint))
}

/// The different 3D packages a board uses, with how many parts use each.
pub fn wanted(brd: &Node) -> Vec<(Package, usize)> {
    let mut out: Vec<(Package, usize)> = vec![];
    for e in brd.list("elements") {
        if e.s("populate") == "no" {
            continue;
        }
        let Some(p) = package_of(brd, e) else { continue };
        match out.iter_mut().find(|x| x.0.id == p.id && x.0.version == p.version) {
            Some(x) => x.1 += 1,
            None => out.push((p, 1)),
        }
    }
    out
}

#[derive(Debug)]
pub enum Failure {
    /// The sign-in has run out or never happened.
    SignedOut,
    Other(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Failure::SignedOut => f.write_str("You are not signed in to Autodesk"),
            Failure::Other(why) => f.write_str(why),
        }
    }
}

struct Reply {
    status: u16,
    json: bool,
    body: Vec<u8>,
}

pub struct Client {
    agent: ureq::Agent,
    server: String,
    site: String,
    /// Name and value of each session cookie; only ever held in memory.
    cookies: Vec<(String, String)>,
    /// How long to wait between asking whether a model is ready.
    pub pause: Duration,
    /// Told the bytes of a model that have arrived and how many there are in
    /// all, or 0 when the server does not say.
    pub progress: Option<Box<dyn FnMut(u64, u64) + Send>>,
    /// Set while the reply being read is a model.
    watching: bool,
}

impl Client {
    pub fn new(server: String, site: String, cookies: Vec<(String, String)>) -> Client {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(90)))
            // Redirects are followed by hand, to choose who sees the cookies.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build();
        Client { agent: config.into(), server, site, cookies, pause: Duration::from_secs(5), progress: None, watching: false }
    }

    fn send(&mut self, post: bool, url: &str) -> Result<Reply, Failure> {
        let mut url = url.to_string();
        for _ in 0..5 {
            let ours = url.starts_with(&format!("{}/", self.server));
            let cookie = self.cookies.iter().map(|c| format!("{}={}", c.0, c.1)).collect::<Vec<_>>().join("; ");
            let failed = |e: ureq::Error| Failure::Other(format!("Could not reach library.io: {e}"));
            let mut response = if post {
                let mut r = self.agent.post(&url).header("Origin", &self.site).header("Referer", &format!("{}/", self.site));
                if ours {
                    r = r.header("Cookie", &cookie);
                }
                r.send_empty().map_err(failed)?
            } else {
                let mut r = self.agent.get(&url).header("Origin", &self.site).header("Referer", &format!("{}/", self.site));
                if ours {
                    r = r.header("Cookie", &cookie);
                }
                r.call().map_err(failed)?
            };
            let status = response.status().as_u16();
            if ours {
                for set in response.headers().get_all("set-cookie") {
                    if let Some((name, value)) = set.to_str().ok().and_then(|s| s.split(';').next()).and_then(|s| s.split_once('=')) {
                        self.cookies.retain(|c| c.0 != name.trim());
                        self.cookies.push((name.trim().into(), value.trim().into()));
                    }
                }
            }
            let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
            if (300..400).contains(&status) {
                let Some(to) = header("location") else { return Err(Failure::Other("library.io sent a redirect to nowhere".into())) };
                url = if to.starts_with('/') {
                    let host_end = url.find("://").map(|i| i + 3).and_then(|i| url[i..].find('/').map(|j| i + j)).unwrap_or(url.len());
                    format!("{}{to}", &url[..host_end])
                } else {
                    to
                };
                continue;
            }
            let json = header("content-type").is_some_and(|t| t.contains("json"));
            let total = response.body().content_length().unwrap_or(0);
            let body = match &mut self.progress {
                Some(report) if self.watching && status == 200 && !json => {
                    let mut reader = response.body_mut().with_config().limit(200_000_000).reader();
                    let (mut body, mut chunk) = (vec![], vec![0; 32 * 1024]);
                    loop {
                        let n = reader.read(&mut chunk).map_err(|e| Failure::Other(format!("The download stopped part way: {e}")))?;
                        if n == 0 {
                            break body;
                        }
                        body.extend_from_slice(&chunk[..n]);
                        report(body.len() as u64, total);
                    }
                }
                _ => response.body_mut().with_config().limit(200_000_000).read_to_vec().map_err(failed)?,
            };
            return Ok(Reply { status, json, body });
        }
        Err(Failure::Other("library.io redirected too many times".into()))
    }

    /// Renews a lapsed session the way the website does.
    fn recover(&mut self) -> Result<bool, Failure> {
        let base = format!("{}/{TENANT}/actions", self.server);
        if self.send(true, &format!("{base}/login/oauthtoken"))?.status == 200 {
            return Ok(true);
        }
        if self.send(true, &format!("{base}/refreshToken"))?.status != 204 {
            return Ok(false);
        }
        Ok(self.send(true, &format!("{base}/login/oauthtoken"))?.status == 200)
    }

    fn get(&mut self, path: &str) -> Result<Reply, Failure> {
        let url = format!("{}/{TENANT}/{path}", self.server);
        let mut reply = self.send(false, &url)?;
        if reply.status == 401 && self.recover()? {
            reply = self.send(false, &url)?;
        }
        match reply.status {
            401 => Err(Failure::SignedOut),
            _ => Ok(reply),
        }
    }

    pub fn signed_in(&mut self) -> bool {
        self.get("actions/userUsageInfoFromSession").is_ok_and(|r| r.status == 200)
    }

    fn json(&mut self, path: &str, what: &str) -> Result<Value, Failure> {
        let reply = self.get(path)?;
        if reply.status != 200 {
            return Err(refused(what, &reply));
        }
        serde_json::from_slice(&reply.body).map_err(|_| Failure::Other(format!("library.io's {what} was not in the expected form")))
    }

    /// Fetches the STEP model of a package into the cache. False when the
    /// package has no model of its own.
    pub fn fetch(&mut self, package: &Package, cache: &Path) -> Result<bool, Failure> {
        let file = package.file(cache);
        if file.exists() {
            return Ok(true);
        }
        let (id, version) = (&package.id, &package.version);
        let doc = self.json(&format!("packages/{id}/versions/{version}/colabDoc?datamodel_version=9"), "package record")?;
        std::fs::create_dir_all(cache).map_err(|e| Failure::Other(format!("Could not make the model folder: {e}")))?;
        let body = doc.get("body").ok_or_else(|| Failure::Other("library.io's package record was not in the expected form".into()))?;
        // The record is kept beside the model: it says how the model sits.
        let _ = std::fs::write(cache.join(format!("{id}-{version}.json")), body.get("model3d").unwrap_or(&Value::Null).to_string());
        let Some(model) = body.get("model3d").and_then(|m| m.get("assetId")) else { return Ok(false) };
        let model = match model {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if model.is_empty() || !model.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)) {
            return Ok(false);
        }
        let body = self.model(&model)?;
        let part = file.with_extension("part");
        std::fs::write(&part, &body)
            .and_then(|()| std::fs::rename(&part, &file))
            .map_err(|e| Failure::Other(format!("Could not keep the model: {e}")))?;
        Ok(true)
    }

    /// The STEP file of one of library.io's 3D models. Its website reads the
    /// file from `model`, while its search results name `step`, so both are
    /// tried, at once and again when the status says the model is ready.
    pub fn model(&mut self, model: &str) -> Result<Vec<u8>, Failure> {
        let mut tried = String::new();
        for attempt in 0.. {
            let reply = self.get(&format!("3dmodels/{model}/model/status"))?;
            let status = serde_json::from_slice::<Value>(&reply.body)
                .ok()
                .filter(|_| reply.status == 200)
                .and_then(|v| v.get("status").and_then(Value::as_str).map(|s| s.chars().take(40).collect::<String>()));
            let ready = matches!(status.as_deref(), Some("complete" | "success"));
            // "conflict" is what it says of a model it never made a STEP file for.
            let waiting = !ready && status.as_deref().is_some_and(|s| s != "failed" && s != "conflict");
            if attempt == 0 || ready {
                let first = match self.step_file(&format!("3dmodels/{model}/model")) {
                    Err(Failure::SignedOut) => None,
                    other => Some(other?),
                };
                if let Some(Ok(body)) = first {
                    return Ok(body);
                }
                let second = match self.step_file(&format!("3dmodels/{model}/step")) {
                    Ok(Ok(body)) => return Ok(body),
                    Ok(Err(why)) => why,
                    Err(why) => why.to_string(),
                };
                // Neither had it, and the first was refused: say that.
                let Some(Err(first)) = first else { return Err(Failure::SignedOut) };
                tried = format!("model: {first}, step: {second}");
            }
            if waiting && attempt < 11 {
                std::thread::sleep(self.pause);
                continue;
            }
            let status = status.unwrap_or_else(|| format!("HTTP {}", reply.status));
            return Err(Failure::Other(if waiting {
                format!("library.io is still preparing this model (status {status}; {tried}). Try again later.")
            } else {
                format!("library.io gave no STEP file for this model (status {status}; {tried}). Try another one.")
            }));
        }
        unreachable!()
    }

    /// The STEP file at one address, or in a few words what was there instead.
    fn step_file(&mut self, path: &str) -> Result<Result<Vec<u8>, String>, Failure> {
        self.watching = true;
        let reply = self.get(path);
        self.watching = false;
        let reply = reply?;
        Ok(if reply.status != 200 {
            Err(format!("HTTP {}", reply.status))
        } else if reply.json || !reply.body.starts_with(b"ISO-10303-21") {
            Err("not a STEP file".into())
        } else {
            Ok(reply.body)
        })
    }

    /// Searches library.io's public 3D models, as its website does without a
    /// sign-in.
    pub fn search(&mut self, words: &str, start: u64) -> Result<Found, Failure> {
        let words: String = words
            .trim()
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect();
        let reply = self.json(&format!("explore/3dmodels?q={words}&start={start}&rows={PAGE}"), "search")?;
        let list = reply.get("results").and_then(Value::as_array).ok_or_else(|| Failure::Other("library.io's search was not in the expected form".into()))?;
        let text = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").chars().take(300).collect::<String>();
        let results = list
            .iter()
            .filter_map(|m| {
                let id = m.get("id").and_then(Value::as_u64)?;
                Some(Listed {
                    id: id.to_string(),
                    name: text(m, "name"),
                    description: text(m, "description"),
                    maker: text(m, "hub_name"),
                    picture: format!("{}/{TENANT}/explore/3dmodels/{id}/thumbnail", self.server),
                    // Many are Fusion drawings only, and name no STEP file.
                    step: m.get("model3d").and_then(Value::as_str).is_some_and(|s| !s.is_empty()),
                })
            })
            .collect();
        Ok(Found { total: reply.get("numberOfResults").and_then(Value::as_u64).unwrap_or(0), results })
    }
}

/// How many models one page of a search holds.
const PAGE: u64 = 24;

#[derive(serde::Serialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub description: String,
    pub maker: String,
    pub picture: String,
    /// Whether library.io lists a STEP file for it.
    pub step: bool,
}

#[derive(serde::Serialize)]
pub struct Found {
    pub total: u64,
    pub results: Vec<Listed>,
}

fn refused(what: &str, reply: &Reply) -> Failure {
    let said = serde_json::from_slice::<Value>(&reply.body)
        .ok()
        .and_then(|v| v.pointer("/error/message").and_then(Value::as_str).map(str::to_string));
    Failure::Other(format!("library.io refused the {what} ({}{})", reply.status, said.map(|s| format!(": {s}")).unwrap_or_default()))
}
