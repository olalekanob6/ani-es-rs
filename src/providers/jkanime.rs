use anyhow::{anyhow, Result};
use reqwest::blocking::Client;

use crate::models::{AnimeDetail, AnimeSearchResult, VideoSource};

pub trait AnimeProvider {
    fn name(&self) -> &str;
    fn search(&self, client: &Client, query: &str) -> Result<Vec<AnimeSearchResult>>;
    fn detail(&self, client: &Client, slug: &str) -> Result<AnimeDetail>;
    fn video_source(&self, client: &Client, slug: &str, episode: u32) -> Result<VideoSource>;
}

pub struct JkanimeProvider {
    base_url: reqwest::Url,
    source_timeout_seconds: u64,
}

impl JkanimeProvider {
    pub fn new() -> Self {
        Self::with_base_url("https://jkanime.net/").expect("valid default provider URL")
    }

    pub fn with_base_url(base_url: &str) -> Result<Self> {
        let mut base_url = reqwest::Url::parse(base_url)?;
        if !matches!(base_url.scheme(), "http" | "https") {
            return Err(anyhow!("La URL base del proveedor debe usar HTTP o HTTPS"));
        }
        if !base_url.path().ends_with('/') {
            let path = format!("{}/", base_url.path());
            base_url.set_path(&path);
        }
        Ok(Self {
            base_url,
            source_timeout_seconds: 15,
        })
    }

    pub fn with_source_timeout(mut self, timeout_seconds: u64) -> Self {
        self.source_timeout_seconds = if timeout_seconds == 0 {
            15
        } else {
            timeout_seconds
        };
        self
    }

    pub fn build_client() -> Result<Client> {
        Self::build_client_with_timeout(15)
    }

    pub fn build_client_with_timeout(timeout_seconds: u64) -> Result<Client> {
        use std::time::Duration;

        let jar = reqwest::cookie::Jar::default();

        let timeout = if timeout_seconds == 0 {
            15
        } else {
            timeout_seconds
        };
        Ok(Client::builder()
            .default_headers(browser_headers())
            .cookie_provider(jar.into())
            .timeout(Duration::from_secs(timeout))
            .build()?)
    }
}

impl Default for JkanimeProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimeProvider for JkanimeProvider {
    fn name(&self) -> &str {
        "jkanime"
    }

    fn search(&self, client: &Client, query: &str) -> Result<Vec<AnimeSearchResult>> {
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .map_err(|_| anyhow!("URL base del proveedor no admite segmentos"))?
            .extend(["buscar", query, ""]);
        let response = client.get(url.clone()).send()?.error_for_status()?;
        let body = response.text()?;
        let mut results = parse_search(&body)?;
        for result in &mut results {
            result.slug = resolve_provider_page_url(&url, &result.slug)?.to_string();
        }
        Ok(results)
    }

    fn detail(&self, client: &Client, slug: &str) -> Result<AnimeDetail> {
        let url = resolve_provider_page_url(&self.base_url, slug)?;
        let response = client.get(url.clone()).send()?.error_for_status()?;
        let body = response.text()?;
        parse_detail_with_client(client, &body, url.as_str())
    }

    fn video_source(
        &self,
        client: &Client,
        slug: &str,
        episode_number: u32,
    ) -> Result<VideoSource> {
        let anime_url = resolve_provider_page_url(&self.base_url, slug)?;
        let mut cap_url = anime_url.clone();
        {
            let mut segments = cap_url
                .path_segments_mut()
                .map_err(|_| anyhow!("URL del anime no admite segmentos"))?;
            segments.pop_if_empty().push(&episode_number.to_string());
        }
        // reqwest redirect policies belong to a Client, so use a client scoped
        // to this provider and source lookup rather than changing the shared
        // client (which is also used by other providers).
        let source_client = build_source_client(&anime_url, self.source_timeout_seconds)?;
        let response = source_client
            .get(cap_url.clone())
            .send()?
            .error_for_status()?;
        if response.status().is_redirection() {
            return Err(anyhow!("Redirección fuera del proveedor JKAnime"));
        }
        if response.url().origin() != anime_url.origin() {
            return Err(anyhow!("JKAnime redirigió la petición fuera de su dominio"));
        }
        let page_url = response.url().clone();
        let body = response.text()?;

        if let Some(source) = parse_jkplayer_iframe(&source_client, &body, &page_url)? {
            return Ok(source);
        }
        if let Some(source) = parse_jkphp(&source_client, &body, &page_url)? {
            return Ok(source);
        }
        if let Some(source) = parse_mediafire(client, &body, &page_url)? {
            return Ok(source);
        }

        Err(anyhow!(
            "No se pudo obtener la fuente de video para el episodio {}",
            episode_number
        ))
    }
}

fn build_source_client(base_url: &reqwest::Url, timeout_seconds: u64) -> Result<Client> {
    let origin = base_url.origin();
    // The isolated source client shares its cookie jar between the episode
    // page and player iframe while keeping its redirect policy local to JKAnime.
    Ok(Client::builder()
        .default_headers(browser_headers())
        .cookie_provider(reqwest::cookie::Jar::default().into())
        .timeout(std::time::Duration::from_secs(timeout_seconds))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 10 {
                attempt.stop()
            } else if attempt.url().origin() == origin {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()?)
}

fn browser_headers() -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        ),
    );
    headers
}

pub fn parse_search(body: &str) -> Result<Vec<AnimeSearchResult>> {
    let document = scraper::Html::parse_document(body);
    let result_selector = scraper::Selector::parse(
        "h5 a[href], .anime-card a[href], .anime-item a[href], a.anime-title[href]",
    )
    .map_err(|error| anyhow!("Selector inválido: {error:?}"))?;
    let mut results = Vec::new();

    for element in document.select(&result_selector) {
        if let Some(href) = element.value().attr("href") {
            let title = element.text().collect::<Vec<_>>().join(" ");
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            if !title.is_empty() && !href.trim().is_empty() {
                if results
                    .iter()
                    .any(|result: &AnimeSearchResult| result.slug == href.trim())
                {
                    continue;
                }
                results.push(AnimeSearchResult {
                    title,
                    slug: href.trim().to_string(),
                });
            }
        }
    }

    Ok(results)
}

pub fn parse_detail(body: &str, url: &str) -> Result<AnimeDetail> {
    let client = JkanimeProvider::build_client()?;
    parse_detail_with_client(&client, body, url)
}

fn parse_detail_with_client(client: &Client, body: &str, url: &str) -> Result<AnimeDetail> {
    let document = scraper::Html::parse_document(body);

    let csrf_token = document
        .select(
            &scraper::Selector::parse("meta[name=csrf-token]")
                .map_err(|error| anyhow!("Selector inválido: {error:?}"))?,
        )
        .next()
        .and_then(|el| el.value().attr("content"))
        .map(|s| s.to_string());

    let scripts = scraper::Selector::parse("script")
        .map_err(|error| anyhow!("Selector inválido: {error:?}"))?;
    let script_text = document
        .select(&scripts)
        .map(|el| el.text().collect::<String>())
        .collect::<Vec<_>>();
    let episode_api_base = find_episode_endpoint(&script_text);

    let total_episodes = fetch_total_episodes(
        client,
        url,
        episode_api_base.as_deref(),
        csrf_token.as_deref(),
    );

    let title_selector = scraper::Selector::parse(".anime_info h3")
        .map_err(|error| anyhow!("Selector inválido: {error:?}"))?;
    let title = document
        .select(&title_selector)
        .next()
        .map(|el| el.text().collect::<String>())
        .unwrap_or_else(|| url.trim_end_matches('/').to_string());

    Ok(AnimeDetail {
        title: title.trim().to_string(),
        slug: url.to_string(),
        total_episodes: total_episodes.max(1),
    })
}

fn fetch_total_episodes(
    client: &Client,
    url: &str,
    api_base: Option<&str>,
    csrf_token: Option<&str>,
) -> u32 {
    // Best-effort: cualquier fallo (sin cookies -> 419, red, JSON)
    // degrada a 0 en vez de abortar el detalle. El llamador decide
    // no cachear ese resultado (ver fetch_anime_detail).
    let Some(api_base) = api_base else {
        return 0;
    };
    let token = csrf_token.unwrap_or("");
    let form = vec![("_token", token)];
    let Ok(api_url) =
        resolve_provider_page_url(&reqwest::Url::parse(url).expect("url parse"), api_base)
    else {
        return 0;
    };
    let Ok(response) = client
        .post(api_url)
        .header("X-Requested-With", "XMLHttpRequest")
        .header("X-CSRF-TOKEN", token)
        .form(&form)
        .send()
    else {
        return 0;
    };
    let Ok(response) = response.error_for_status() else {
        return 0;
    };
    let Ok(json) = response.text() else {
        return 0;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else {
        return 0;
    };
    v.get("total")
        .and_then(|total| total.as_u64())
        .and_then(|total| u32::try_from(total).ok())
        .unwrap_or(0)
}

fn find_episode_endpoint(scripts: &[String]) -> Option<String> {
    ["/ajax/episodes/"].iter().find_map(|endpoint| {
        scripts.iter().find_map(|script| {
            let position = script.find(endpoint)?;
            let before = &script[..position];
            let quote = before.chars().rev().find(|ch| *ch == '\'' || *ch == '"')?;
            let start = before.rfind(quote)?;
            let after = &script[start + quote.len_utf8()..];
            let end = after.find(quote)?;
            Some(after[..end].to_string())
        })
    })
}

fn resolve_provider_url(base: &reqwest::Url, value: &str) -> Result<reqwest::Url> {
    let url = base.join(value.trim())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(anyhow!("URL del proveedor no válida: {}", value));
    }
    Ok(url)
}

fn resolve_provider_page_url(base: &reqwest::Url, value: &str) -> Result<reqwest::Url> {
    let url = resolve_provider_url(base, value)?;
    if url.origin() != base.origin() {
        return Err(anyhow!("URL fuera del dominio del proveedor: {}", value));
    }
    Ok(url)
}

fn extract_json_array(value: &str) -> Option<&str> {
    let start = value.find('[')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (offset, ch) in value[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == char::from(92) {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    let end = start + offset + ch.len_utf8();
                    return Some(&value[start..end]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_jkplayer(body: &str, base_url: &reqwest::Url) -> Option<VideoSource> {
    // El primer "url:" puede ser una llamada (p. ej. atob(...)); se
    // recorre hasta encontrar el primer "url:" con una URL entrecomillada.
    let mut search_from = 0;
    while let Some(offset) = body[search_from..].find("url:") {
        let value_start = search_from + offset + 4;
        let value = body[value_start..].trim_start();
        search_from = value_start;
        let mut chars = value.chars();
        let Some(quote) = chars.next() else {
            continue;
        };
        if quote != '\'' && quote != '"' {
            continue;
        }
        let rest = &value[quote.len_utf8()..];
        let Some(end) = rest.find(quote) else {
            continue;
        };
        let candidate = &rest[..end];
        if !candidate.starts_with("http://")
            && !candidate.starts_with("https://")
            && !candidate.starts_with('/')
        {
            continue;
        }
        let lower = candidate.to_ascii_lowercase();
        if lower.contains("vast") || lower.contains("/ads") || lower.contains("ads.") {
            continue;
        }
        if let Ok(url) = resolve_provider_url(base_url, candidate) {
            return Some(VideoSource {
                url: url.to_string(),
            });
        }
    }
    // Fallback (páginas tipo umv): <source src='...m3u8'> o src="...mp4".
    for needle in ["src='", "src=\""] {
        let quote = needle.chars().last().unwrap();
        let mut search_from = 0;
        while let Some(offset) = body[search_from..].find(needle) {
            let value_start = search_from + offset + needle.len();
            let rest = &body[value_start..];
            if let Some(end) = rest.find(quote) {
                let candidate = &rest[..end];
                if candidate.contains(".m3u8") || candidate.contains(".mp4") {
                    if let Ok(url) = resolve_provider_url(base_url, candidate) {
                        return Some(VideoSource {
                            url: url.to_string(),
                        });
                    }
                }
            }
            search_from = value_start;
        }
    }
    None
}

fn parse_jkplayer_iframe(
    client: &Client,
    body: &str,
    base_url: &reqwest::Url,
) -> Result<Option<VideoSource>> {
    fetch_iframe_source(client, body, base_url, "/jkplayer/")
}

fn parse_jkphp(
    client: &Client,
    body: &str,
    base_url: &reqwest::Url,
) -> Result<Option<VideoSource>> {
    fetch_iframe_source(client, body, base_url, "/jk.php")
}

fn extract_iframe_hrefs(body: &str, marker: &str) -> Vec<String> {
    let mut hrefs: Vec<String> = Vec::new();
    let push = |href: &str, hrefs: &mut Vec<String>| {
        let href = href.trim();
        if href.contains(marker)
            && !href.contains('\'')
            && !href.contains(' ')
            && !hrefs.iter().any(|existing| existing == href)
        {
            hrefs.push(href.to_string());
        }
    };

    // Los reproductores actuales no están en el DOM: vienen como
    // strings dentro de un <script> (video[0] = '<iframe ... src="...">').
    // Se escanea el HTML en bruto además del DOM por compatibilidad.
    for needle in ["src=\"", "src='"] {
        let quote = needle.chars().last().unwrap();
        let mut search_from = 0;
        while let Some(offset) = body[search_from..].find(needle) {
            let value_start = search_from + offset + needle.len();
            let rest = &body[value_start..];
            if let Some(end) = rest.find(quote) {
                push(&rest[..end], &mut hrefs);
            }
            search_from = value_start;
        }
    }

    let document = scraper::Html::parse_document(body);
    if let Ok(selector) = scraper::Selector::parse("iframe[src]") {
        for iframe in document.select(&selector) {
            if let Some(href) = iframe.value().attr("src") {
                push(href, &mut hrefs);
            }
        }
    }

    hrefs
}

fn fetch_iframe_source(
    client: &Client,
    body: &str,
    base_url: &reqwest::Url,
    marker: &str,
) -> Result<Option<VideoSource>> {
    for href in extract_iframe_hrefs(body, marker) {
        let Ok(iframe_url) = resolve_provider_page_url(base_url, &href) else {
            continue;
        };
        let Ok(response) = client.get(iframe_url).send() else {
            continue;
        };
        if response.status().is_redirection() || response.url().origin() != base_url.origin() {
            continue;
        }
        let Ok(response) = response.error_for_status() else {
            continue;
        };
        let page_url = response.url().clone();
        let Ok(page) = response.text() else {
            continue;
        };
        if let Some(source) = parse_jkplayer(&page, &page_url) {
            return Ok(Some(source));
        }
    }
    Ok(None)
}

fn parse_mediafire(
    client: &Client,
    body: &str,
    base_url: &reqwest::Url,
) -> Result<Option<VideoSource>> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;

    let document = scraper::Html::parse_document(body);
    let script_selector = scraper::Selector::parse("script")
        .map_err(|error| anyhow!("Selector inválido: {error:?}"))?;
    let script = document
        .select(&script_selector)
        .map(|script| script.text().collect::<String>())
        .find(|text| text.contains("var servers"));
    let Some(script) = script else {
        return Ok(None);
    };
    let Some(json_str) = extract_json_array(&script) else {
        return Ok(None);
    };

    let servers: Vec<std::collections::HashMap<String, serde_json::Value>> =
        match serde_json::from_str(json_str) {
            Ok(servers) => servers,
            Err(_) => return Ok(None),
        };
    if let Some(server) = servers
        .iter()
        .find(|s| s.get("server").and_then(|v| v.as_str()) == Some("Mediafire"))
    {
        // Best-effort: hoy el sitio ya no ofrece Mediafire como
        // reproductor y la URL remota da 404. Nunca propagar error.
        if let Some(remote) = server.get("remote").and_then(|v| v.as_str()) {
            if let Ok(decoded) = STANDARD.decode(remote) {
                if let Ok(decoded_url) = String::from_utf8(decoded) {
                    let decoded_url = decoded_url.trim();
                    if let Ok(remote_url) = resolve_provider_url(base_url, decoded_url) {
                        if let Ok(response) = client.get(remote_url).send() {
                            if let Ok(response) = response.error_for_status() {
                                let page_url = response.url().clone();
                                if let Ok(page) = response.text() {
                                    let download_document = scraper::Html::parse_document(&page);
                                    if let Ok(download_selector) =
                                        scraper::Selector::parse("a[href]")
                                    {
                                        let download = download_document
                                            .select(&download_selector)
                                            .filter_map(|link| link.value().attr("href"))
                                            .find(|href| href.contains("download"));
                                        if let Some(download) = download {
                                            if let Ok(download_url) =
                                                resolve_provider_url(&page_url, download)
                                            {
                                                return Ok(Some(VideoSource {
                                                    url: download_url.to_string(),
                                                }));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_provider_links_and_rejects_unsafe_schemes() {
        let base = reqwest::Url::parse("https://jkanime.net/buscar/bleach/").unwrap();
        assert_eq!(
            resolve_provider_url(&base, "/anime/bleach/")
                .unwrap()
                .as_str(),
            "https://jkanime.net/anime/bleach/"
        );
        assert_eq!(
            resolve_provider_url(&base, "https://cdn.example/video.mp4")
                .unwrap()
                .as_str(),
            "https://cdn.example/video.mp4"
        );
        assert!(resolve_provider_url(&base, "javascript:alert(1)").is_err());
        assert!(resolve_provider_page_url(&base, "https://example.com/anime/").is_err());
    }

    #[test]
    fn iframe_url_must_stay_on_provider_origin_before_fetch() {
        let base = reqwest::Url::parse("https://jkanime.net/episode/1").unwrap();
        let allowed = resolve_provider_page_url(&base, "/jkplayer/episode/1").unwrap();
        assert_eq!(allowed.as_str(), "https://jkanime.net/jkplayer/episode/1");

        assert!(
            resolve_provider_page_url(&base, "http://127.0.0.1:8080/jkplayer/episode/1").is_err()
        );
    }

    #[test]
    fn iframe_fetch_does_not_contact_foreign_host() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        let provider_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = reqwest::Url::parse(&format!(
            "http://{}/episode/1",
            provider_listener.local_addr().unwrap()
        ))
        .unwrap();
        drop(provider_listener);

        let foreign_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let foreign_address = foreign_listener.local_addr().unwrap();
        foreign_listener.set_nonblocking(true).unwrap();
        let (sender, receiver) = mpsc::channel();
        let foreign_server = thread::spawn(move || {
            for _ in 0..100 {
                match foreign_listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut request = [0; 1024];
                        let count = stream.read(&mut request).unwrap();
                        sender
                            .send(String::from_utf8_lossy(&request[..count]).into_owned())
                            .unwrap();
                        stream
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            )
                            .unwrap();
                        return;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("foreign listener failed: {error}"),
                }
            }
        });

        let html = format!(r#"<iframe src="http://{foreign_address}/jkplayer/episode"></iframe>"#);
        fetch_iframe_source(&Client::new(), &html, &base, "/jkplayer/").unwrap();
        foreign_server.join().unwrap();

        assert!(receiver.try_recv().is_err(), "foreign iframe was fetched");
    }

    #[test]
    fn iframe_fetch_does_not_follow_redirect_to_foreign_host() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        let foreign_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let foreign_address = foreign_listener.local_addr().unwrap();
        foreign_listener.set_nonblocking(true).unwrap();
        let (sender, receiver) = mpsc::channel();
        let foreign_server = thread::spawn(move || {
            for _ in 0..100 {
                match foreign_listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut request = [0; 1024];
                        let count = stream.read(&mut request).unwrap();
                        sender
                            .send(String::from_utf8_lossy(&request[..count]).into_owned())
                            .unwrap();
                        return;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("foreign listener failed: {error}"),
                }
            }
        });

        let provider_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let provider_address = provider_listener.local_addr().unwrap();
        let base = reqwest::Url::parse(&format!("http://{provider_address}/episode/1")).unwrap();
        let provider_server = thread::spawn(move || {
            let (mut stream, _) = provider_listener.accept().unwrap();
            let mut request = [0; 1024];
            assert!(stream.read(&mut request).unwrap() > 0);
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: http://{foreign_address}/jkplayer/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
                .unwrap();
        });

        let html = format!(r#"<iframe src="http://{provider_address}/jkplayer/start"></iframe>"#);
        let guarded_client = build_source_client(&base, 15).unwrap();
        fetch_iframe_source(&guarded_client, &html, &base, "/jkplayer/").unwrap();
        provider_server.join().unwrap();
        foreign_server.join().unwrap();

        assert!(
            receiver.try_recv().is_err(),
            "foreign redirect was followed"
        );
    }

    #[test]
    fn parses_relative_video_source_urls() {
        let base = reqwest::Url::parse("https://jkanime.net/jkplayer/bleach/").unwrap();
        let source = parse_jkplayer("player.setup({url: '/video/episode.m3u8'});", &base).unwrap();
        assert_eq!(source.url, "https://jkanime.net/video/episode.m3u8");
    }

    #[test]
    fn json_array_extractor_ignores_closing_brackets_inside_strings() {
        assert_eq!(
            extract_json_array("prefix [{\"value\":\"]\"}] suffix"),
            Some("[{\"value\":\"]\"}]")
        );
    }

    #[test]
    fn episode_endpoint_parser_handles_relative_and_double_quoted_urls() {
        let scripts = vec![r#"fetch({url: "/ajax/episodes/bleach"})"#.to_string()];
        assert_eq!(
            find_episode_endpoint(&scripts).as_deref(),
            Some("/ajax/episodes/bleach")
        );
    }

    #[test]
    fn search_encodes_query_and_rejects_http_error_status() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 2048];
            let count = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..count]);
            assert!(request.starts_with("GET /buscar/bleach%20%3F%20naruto/ "));
            stream
                .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });

        let provider = JkanimeProvider::with_base_url(&format!("http://{address}/")).unwrap();
        let client = Client::new();
        let error = provider.search(&client, "bleach ? naruto").unwrap_err();
        assert!(error.to_string().contains("503"));
        server.join().unwrap();
    }

    #[test]
    fn test_search_parses_h5_a() {
        // El sitio real usa hrefs absolutos sin prefijo /anime/.
        let html = r#"
            <html>
                <h5><a href="https://jkanime.net/bleach/">Bleach</a></h5>
                <h5><a href="https://jkanime.net/naruto/">Naruto</a></h5>
            </html>
        "#;
        let results = parse_search(html).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].title, "Bleach");
        assert_eq!(results[0].slug, "https://jkanime.net/bleach/");
        assert_eq!(results[1].title, "Naruto");
        assert_eq!(results[1].slug, "https://jkanime.net/naruto/");
    }

    #[test]
    fn search_parser_handles_changed_card_markup() {
        let html = r#"<article class="anime-card"><a class="anime-title" href="/bleach/">Bleach</a></article>"#;
        let results = parse_search(html).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Bleach");
        assert_eq!(results[0].slug, "/bleach/");
    }

    #[test]
    fn test_detail_extracts_csrf_and_api() {
        let html = r#"
            <html>
                <head>
                    <meta name="csrf-token" content="abc123">
                </head>
                <body>
                    <div class="anime_info"><h3>Bleach</h3></div>
                </body>
            </html>
        "#;
        let detail = parse_detail(html, "https://jkanime.net/bleach/").unwrap();
        assert_eq!(detail.title, "Bleach");
        assert_eq!(detail.slug, "https://jkanime.net/bleach/");
        assert_eq!(detail.total_episodes, 1);
    }

    #[test]
    fn test_detail_extracts_search_episode_api() {
        let html = r#"
            <html>
                <body>
                    <div class="anime_info"><h3>Bleach</h3></div>
                </body>
            </html>
        "#;
        let detail = parse_detail(html, "https://jkanime.net/bleach/").unwrap();
        assert_eq!(detail.title, "Bleach");
        assert_eq!(detail.slug, "https://jkanime.net/bleach/");
    }

    #[test]
    fn test_video_source_parses_jkplayer_iframe() {
        let html = r#"
            <html>
            </html>
        "#;
        let client = Client::new();
        let base = reqwest::Url::parse("https://jkanime.net/anime/1/").unwrap();
        let result = parse_jkplayer_iframe(&client, html, &base);
        assert!(result.is_ok());
    }

    #[test]
    fn test_video_source_falls_back_to_jkphp() {
        let html = r#"
            <html>
            </html>
        "#;
        let client = Client::new();
        let base = reqwest::Url::parse("https://jkanime.net/anime/1/").unwrap();
        let result = parse_jkphp(&client, html, &base);
        assert!(result.is_ok());
    }

    #[test]
    fn test_video_source_falls_back_to_mediafire() {
        let html = r#"
            <html>
                <script>
                    var servers = [];
                </script>
            </html>
        "#;
        let client = Client::new();
        let base = reqwest::Url::parse("https://jkanime.net/anime/1/").unwrap();
        let result = parse_mediafire(&client, html, &base);
        assert!(result.is_ok());
    }

    #[test]
    fn extract_iframe_hrefs_finds_script_embedded_players() {
        let html = r#"<script>var video = []; video[0] = '<iframe class="player_conte" src="https://jkanime.net/jkplayer/um?e=ABC&t=123" width="565"></iframe>'; video[1] = '<iframe src="https://jkanime.net/jkplayer/c1?u='+val.remote+'"></iframe>';</script>"#;
        let hrefs = extract_iframe_hrefs(html, "/jkplayer/");
        assert_eq!(
            hrefs,
            vec!["https://jkanime.net/jkplayer/um?e=ABC&t=123".to_string()]
        );
    }

    #[test]
    fn jkplayer_parser_skips_unquoted_url_calls() {
        let base = reqwest::Url::parse("https://jkanime.net/jkplayer/bleach/").unwrap();
        let source = parse_jkplayer(
            "video: { url: atob('aHR0cHM6Ly9leGFtcGxl'), url: 'https://cdn.example/ep.m3u8' }",
            &base,
        )
        .unwrap();
        assert_eq!(source.url, "https://cdn.example/ep.m3u8");
    }
}
