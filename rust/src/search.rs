//! The `search` tool: ask's own web search, run in the runtime's process like `fetch`, with no
//! model and no provider behind it. It returns each result's title, address and snippet, for
//! `fetch` to read in full. It is free and needs no key: DuckDuckGo's page, then its lite page,
//! then Mwmbl's open API, then Wikipedia's, so one engine turning searches away doesn't stop
//! the task. Each is told it is ask; none is asked in a way meant to look like a browser.

use crate::{
    fetch::{download, text},
    model::Spec,
};
use regex::Regex;
use reqwest::Url;
use serde_json::{Value, json};
use std::sync::LazyLock;

const MOST: usize = 8;

pub fn spec() -> Spec {
    Spec {
        name: "search".into(),
        description: "Search the web, such as for documentation, error messages or recent releases. Returns results with their title, address and a snippet; read one in full with fetch.".into(),
        input: json!({"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"], "additionalProperties": false}),
    }
}

#[derive(Debug, PartialEq)]
pub struct Found {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a valid pattern")
}

/// `html` cut into the pieces that each start where `start` matches.
fn blocks<'a>(html: &'a str, start: &Regex) -> Vec<&'a str> {
    let at: Vec<usize> = start.find_iter(html).map(|m| m.start()).collect();
    at.iter()
        .enumerate()
        .map(|(i, from)| &html[*from..at.get(i + 1).copied().unwrap_or(html.len())])
        .collect()
}

/// The address behind a DuckDuckGo result link, or `None` for an ad or anything odd.
fn target(href: &str) -> Option<String> {
    let href = href.replace("&amp;", "&");
    let full = if href.starts_with("//") { format!("https:{href}") } else { href };
    let url = Url::parse(&full).ok()?;
    let wrapped = url.query_pairs().find(|(key, _)| key == "uddg").map(|(_, to)| to.into_owned());
    let to = wrapped.unwrap_or(full);
    ((to.starts_with("http://") || to.starts_with("https://")) && !to.contains("duckduckgo.com/y.js")).then_some(to)
}

/// The results on DuckDuckGo's results page, ads left out.
pub fn results(html: &str) -> Vec<Found> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| pattern(r#"<div[^>]+class="[^"]*\bresult\b"#));
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?s)<a[^>]+class="result__a"[^>]+href="([^"]+)"[^>]*>(.*?)</a>"#));
    static SNIPPET: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?s)class="result__snippet"[^>]*>(.*?)</(a|div)>"#));
    let mut out = Vec::new();
    for block in blocks(html, &BLOCK) {
        if block.chars().take(260).collect::<String>().contains("result--ad") {
            continue;
        }
        let Some(link) = LINK.captures(block) else { continue };
        let Some(url) = target(&link[1]) else { continue };
        out.push(Found {
            title: text(&link[2]),
            url,
            snippet: SNIPPET.captures(block).map(|s| text(&s[1])).unwrap_or_default(),
        });
    }
    out
}

/// The results on DuckDuckGo's lite page, ads left out.
pub fn lite(html: &str) -> Vec<Found> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?s)<a[^>]+href="([^"]+)"[^>]*class='result-link'[^>]*>(.*?)</a>"#));
    static SNIPPET: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)class='result-snippet'[^>]*>(.*?)</td>"));
    let mut out = Vec::new();
    for block in blocks(html, &LINK) {
        let Some(link) = LINK.captures(block) else { continue };
        let Some(url) = target(&link[1]) else { continue };
        out.push(Found {
            title: text(&link[2]),
            url,
            snippet: SNIPPET.captures(block).map(|s| text(&s[1])).unwrap_or_default(),
        });
    }
    out
}

/// Mwmbl's results, whose titles and extracts come as runs of text.
pub fn mwmbl(answer: &Value) -> Vec<Found> {
    let join = |runs: &Value| match runs {
        Value::Array(runs) => runs
            .iter()
            .filter_map(|r| r["value"].as_str())
            .collect::<String>()
            .trim()
            .to_string(),
        Value::String(whole) => whole.trim().to_string(),
        _ => String::new(),
    };
    let hits = answer.as_array().map(Vec::as_slice).unwrap_or_default();
    hits.iter()
        .filter_map(|hit| {
            let url = hit["url"]
                .as_str()
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))?;
            Some(Found {
                title: join(&hit["title"]),
                url: url.to_string(),
                snippet: join(&hit["extract"]),
            })
        })
        .collect()
}

/// Wikipedia's search answer, as articles.
pub fn wikipedia(answer: &Value) -> Vec<Found> {
    let hits = answer["query"]["search"].as_array().map(Vec::as_slice).unwrap_or_default();
    hits.iter()
        .filter_map(|hit| {
            let title = hit["title"].as_str()?;
            let mut url = Url::parse("https://en.wikipedia.org/wiki/x").ok()?;
            url.path_segments_mut().ok()?.pop().push(&title.replace(' ', "_"));
            Some(Found {
                title: title.to_string(),
                url: url.to_string(),
                snippet: text(hit["snippet"].as_str().unwrap_or("")),
            })
        })
        .collect()
}

/// A page's body as text.
async fn page(href: &str, form: Option<&str>) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&download(href, form).await?.body).into_owned())
}

/// A results page read by `read`; an empty one that speaks of a captcha is an engine saying no.
fn read(html: &str, read: fn(&str) -> Vec<Found>) -> Result<Vec<Found>, String> {
    let found = read(html);
    let lower = html.to_ascii_lowercase();
    if found.is_empty() && ["anomaly", "captcha", "unusual traffic"].iter().any(|sign| lower.contains(sign)) {
        return Err("turned the search away".into());
    }
    Ok(found)
}

/// Searches the web: the first engine with results wins. `Err` when none answered at all.
async fn web(query: &str) -> Result<Vec<Found>, String> {
    let mut asked = Url::parse("https://api.mwmbl.org/api/v1/search/").expect("an address");
    asked.query_pairs_mut().append_pair("s", query);
    let form = format!("q={}", &asked.query().unwrap_or("")[2..]);
    let mut wiki = Url::parse("https://en.wikipedia.org/w/api.php?action=query&list=search&format=json&srlimit=8").expect("an address");
    wiki.query_pairs_mut().append_pair("srsearch", query);
    let parsed = |body: String| serde_json::from_str::<Value>(&body).map_err(|_| "answered with something that isn't JSON".to_string());
    let mut why = Vec::new();
    for name in ["DuckDuckGo", "DuckDuckGo lite", "Mwmbl", "Wikipedia"] {
        let found = match name {
            "DuckDuckGo" => page("https://html.duckduckgo.com/html/", Some(&form))
                .await
                .and_then(|html| read(&html, results)),
            "DuckDuckGo lite" => page("https://lite.duckduckgo.com/lite/", Some(&form))
                .await
                .and_then(|html| read(&html, lite)),
            "Mwmbl" => page(asked.as_str(), None).await.and_then(parsed).map(|answer| mwmbl(&answer)),
            _ => page(wiki.as_str(), None).await.and_then(parsed).map(|answer| wikipedia(&answer)),
        };
        match found {
            Ok(found) if !found.is_empty() => return Ok(found),
            Ok(_) => why.push(format!("{name} found nothing")),
            Err(e) => why.push(format!("{name} {e}")),
        }
    }
    if why.iter().all(|w| w.ends_with("found nothing")) {
        return Ok(vec![]);
    }
    Err(format!(
        "no search engine answered ({}); try again in a minute, or fetch a page you know",
        why.join("; ")
    ))
}

/// The results as the model reads them: numbered, one address each, at most eight.
fn listed(found: Vec<Found>) -> String {
    let mut seen: Vec<&str> = Vec::new();
    let mut lines = Vec::new();
    for hit in &found {
        if seen.contains(&hit.url.as_str()) || seen.len() == MOST {
            continue;
        }
        seen.push(&hit.url);
        let snippet = if hit.snippet.is_empty() {
            String::new()
        } else {
            format!("\n   {}", hit.snippet)
        };
        lines.push(format!("{}. {}\n   {}{snippet}", seen.len(), hit.title, hit.url));
    }
    if lines.is_empty() {
        "No results; try other words.".into()
    } else {
        lines.join("\n")
    }
}

pub async fn run(input: &Value) -> Result<String, String> {
    let query = input.get("query").and_then(Value::as_str).unwrap_or("").trim();
    if query.is_empty() {
        return Err("query is required".into());
    }
    Ok(listed(web(query).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_engines_answer_is_read_and_ads_are_left_out() {
        let page = r#"<div class="result results_links result--ad"><a class="result__a" href="https://ad.example/">Ad</a></div>
<div class="result results_links"><h2><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fbun.sh%2Fblog%3Fa%3D1&amp;rut=x">Bun <b>1.3</b></a></h2><a class="result__snippet" href="x">A fast &amp; small runtime</a></div>"#;
        assert_eq!(
            results(page),
            [Found {
                title: "Bun 1.3".into(),
                url: "https://bun.sh/blog?a=1".into(),
                snippet: "A fast & small runtime".into()
            }]
        );
        let small = r#"<a rel="nofollow" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fbun.sh%2F&amp;rut=x" class='result-link'>Bun</a></td></tr><tr><td class='result-snippet'>A runtime</td>
<a href="https://duckduckgo.com/y.js?ad=1" class='result-link'>Ad</a>"#;
        assert_eq!(
            lite(small),
            [Found {
                title: "Bun".into(),
                url: "https://bun.sh/".into(),
                snippet: "A runtime".into()
            }]
        );
        let open = json!([{"url": "https://bun.sh/", "title": [{"value": "Bun "}, {"value": "runtime"}], "extract": "Fast"}, {"url": "javascript:x"}]);
        assert_eq!(
            mwmbl(&open),
            [Found {
                title: "Bun runtime".into(),
                url: "https://bun.sh/".into(),
                snippet: "Fast".into()
            }]
        );
        let wiki =
            json!({"query": {"search": [{"title": "Bun (software)", "snippet": "<span class=\"searchmatch\">Bun</span> is a runtime"}]}});
        assert_eq!(
            wikipedia(&wiki),
            [Found {
                title: "Bun (software)".into(),
                url: "https://en.wikipedia.org/wiki/Bun_(software)".into(),
                snippet: "Bun is a runtime".into()
            }]
        );
    }

    #[test]
    fn results_are_numbered_once_each_and_a_captcha_is_not_an_empty_search() {
        let hit = |url: &str| Found {
            title: "T".into(),
            url: url.into(),
            snippet: String::new(),
        };
        let mut many: Vec<Found> = (0..12).map(|n| hit(&format!("https://a.example/{n}"))).collect();
        many.insert(1, hit("https://a.example/0"));
        let shown = listed(many);
        assert!(
            shown.starts_with("1. T\n   https://a.example/0\n2. T\n   https://a.example/1\n")
                && shown.ends_with("8. T\n   https://a.example/7"),
            "{shown}"
        );
        assert_eq!(listed(vec![]), "No results; try other words.");
        assert!(read("<p>Unusual traffic: solve the CAPTCHA</p>", results).is_err());
        assert_eq!(read("<p>nothing here</p>", results), Ok(vec![]));
    }
}
