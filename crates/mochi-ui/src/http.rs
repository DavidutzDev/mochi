//! The app's HTTP client, for `img` with an `https://` source: covers that
//! media players send as URLs (`mpris:artUrl`), which QML's `Image` loads.
//! It runs curl, like the weather module does, so mochi-ui links no TLS
//! stack: GET only, http and https only (redirects too), at most
//! [`MAX_BYTES`], and [`MAX_SECONDS`] in all. The package puts curl on
//! mochid's `PATH`, which mochi-ui inherits.

use std::process::{Command, Stdio};
use std::sync::Arc;

use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use gpui::http_client::http::HeaderValue;
use gpui::http_client::{AsyncBody, HttpClient, Method, Request, Response, StatusCode, Url};

/// The most a download may be, in bytes: gpui's own cap for remote images.
pub const MAX_BYTES: usize = 32 * 1024 * 1024;
/// How long one download may take, redirects included.
pub const MAX_SECONDS: u32 = 20;

/// An [`HttpClient`] that runs `curl`.
#[derive(Debug, Default)]
pub struct CurlClient;

impl CurlClient {
    pub fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

/// curl's arguments for a GET of `url`.
fn arguments(url: &str) -> Vec<String> {
    let max = MAX_BYTES.to_string();
    let time = MAX_SECONDS.to_string();
    [
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--max-redirs",
        "5",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=http,https",
        "--max-time",
        &time,
        "--max-filesize",
        &max,
        "--url",
        url,
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect()
}

/// Runs curl and waits for it: called on a thread of its own.
fn fetch(url: &str) -> anyhow::Result<Vec<u8>> {
    let output = Command::new("curl")
        .args(arguments(url))
        .stdin(Stdio::null())
        .output()
        .map_err(|error| anyhow::anyhow!("can't run curl: {error}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("{}", error.trim().trim_start_matches("curl: "));
    }
    if output.stdout.len() > MAX_BYTES {
        anyhow::bail!("{url} is larger than {MAX_BYTES} bytes");
    }
    Ok(output.stdout)
}

/// What [`CurlClient`] can fetch: a GET of an http or https URL.
fn check(request: &Request<AsyncBody>) -> anyhow::Result<String> {
    if request.method() != Method::GET {
        anyhow::bail!("only GET requests, not {}", request.method());
    }
    let url = request.uri().to_string();
    match request.uri().scheme_str() {
        Some("http" | "https") => Ok(url),
        _ => anyhow::bail!("only http and https URLs, not {url}"),
    }
}

impl HttpClient for CurlClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let url = match check(&request) {
            Ok(url) => url,
            Err(error) => return futures::future::ready(Err(error)).boxed(),
        };
        let (done, answer) = oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("mochi-ui-curl".into())
            .spawn(move || {
                let _ = done.send(fetch(&url));
            });
        if let Err(error) = spawned {
            return futures::future::ready(Err(anyhow::anyhow!("can't start curl: {error}")))
                .boxed();
        }
        async move {
            let bytes = answer
                .await
                .map_err(|_| anyhow::anyhow!("curl stopped"))??;
            Ok(Response::builder()
                .status(StatusCode::OK)
                .body(AsyncBody::from(bytes))?)
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &str) -> Request<AsyncBody> {
        Request::get(url).body(AsyncBody::default()).unwrap()
    }

    #[test]
    fn fetches_only_web_urls_with_get() {
        assert_eq!(
            check(&get("https://i.scdn.co/image/ab67")).unwrap(),
            "https://i.scdn.co/image/ab67"
        );
        assert!(check(&get("http://example.com/a.png")).is_ok());
        assert!(check(&get("ftp://example.com/a.png")).is_err());
        let post = Request::post("https://example.com")
            .body(AsyncBody::default())
            .unwrap();
        assert!(check(&post).is_err());
    }

    #[test]
    fn hands_curl_the_url_as_a_value() {
        let args = arguments("https://example.com/a.png");
        assert_eq!(args.last().map(String::as_str), Some("https://example.com/a.png"));
        assert_eq!(args[args.len() - 2], "--url");
        assert!(args.windows(2).any(|w| w == ["--proto", "=http,https"]));
    }
}
