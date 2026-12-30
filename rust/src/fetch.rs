//! The `fetch` tool: reads a web page for the model, in the runtime's own process, so a
//! read-only task can look things up without a shell. Only http and https to public addresses:
//! each host, the first and every redirect, is resolved once and checked, and the connection
//! goes to the address that was checked. HTML comes back as text; the download and the text are
//! both bounded.

use crate::model::Spec;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::LazyLock,
    time::Duration,
};

const DOWNLOAD: usize = 2 * 1024 * 1024;
/// Characters of a page per call; a long page is read on with `offset`.
const TEXT: usize = 16 * 1024;
const REDIRECTS: usize = 5;

pub fn spec() -> Spec {
    Spec {
        name: "fetch".into(),
        description: "Read a web page or file over http or https, such as documentation. HTML comes back as plain text: 16k characters at a time, with an offset to read on. Only public addresses; nothing on this machine or the local network.".into(),
        input: json!({"type": "object", "properties": {"url": {"type": "string"}, "offset": {"type": "integer", "description": "Character to start from, for reading on in a long page"}}, "required": ["url"], "additionalProperties": false}),
    }
}

/// IPv4 ranges that aren't the public internet, as (address, prefix bits).
const PRIVATE: [([u8; 4], u32); 14] = [
    ([0, 0, 0, 0], 8),
    ([10, 0, 0, 0], 8),
    ([100, 64, 0, 0], 10),
    ([127, 0, 0, 0], 8),
    ([169, 254, 0, 0], 16),
    ([172, 16, 0, 0], 12),
    ([192, 0, 0, 0], 24),
    ([192, 0, 2, 0], 24),
    ([192, 168, 0, 0], 16),
    ([198, 18, 0, 0], 15),
    ([198, 51, 100, 0], 24),
    ([203, 0, 113, 0], 24),
    ([224, 0, 0, 0], 4),
    ([240, 0, 0, 0], 4),
];

/// Whether an address is on the public internet: not this machine, the local network, a cloud
/// metadata service, or an IPv6 form that carries one of those inside it.
pub fn public(address: IpAddr) -> bool {
    let v4 = |a: Ipv4Addr| {
        !PRIVATE
            .iter()
            .any(|(base, bits)| u32::from(a) >> (32 - bits) == u32::from(Ipv4Addr::from(*base)) >> (32 - bits))
    };
    match address {
        IpAddr::V4(a) => v4(a),
        IpAddr::V6(a) => {
            let b = a.octets();
            let inner = |at: usize| v4(Ipv4Addr::new(b[at], b[at + 1], b[at + 2], b[at + 3]));
            if let Some(mapped) = a.to_ipv4_mapped() {
                return v4(mapped);
            }
            match (b[0], b[1], b[2], b[3]) {
                _ if a.is_unspecified() || a.is_loopback() => false,
                (first, ..) if first & 0xfe == 0xfc || first == 0xff => false, // unique local, multicast
                (0xfe, second, ..) if second & 0xc0 == 0x80 => false,          // link-local
                (0x00, 0x64, 0xff, 0x9b) => b[4..12].iter().all(|x| *x == 0) && inner(12), // NAT64; its local-use prefix is refused
                (0x20, 0x02, ..) => inner(2),                                  // 6to4
                (0x20, 0x01, 0x00, 0x00) => false,                             // Teredo
                (0x20, 0x01, 0x0d, 0xb8) => false,                             // documentation
                (0x01, 0x00, 0x00, 0x00) => false,                             // discard
                (first, ..) => first & 0xe0 == 0x20,                           // global unicast, 2000::/3
            }
        }
    }
}

/// A checked address for `host`, or why there isn't one. Every address the name has must be public.
async fn reach(host: &str, port: u16) -> Result<SocketAddr, String> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let addresses: Vec<SocketAddr> = match bare.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((bare, port))
            .await
            .map_err(|_| format!("can't resolve {host}"))?
            .collect(),
    };
    if addresses.is_empty() || !addresses.iter().all(|a| public(a.ip())) {
        return Err(format!("{host} is a private address; ask reaches only the public internet"));
    }
    Ok(addresses[0])
}

static CUT: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    ["script", "style", "noscript", "svg", "head"]
        .iter()
        .map(|tag| Regex::new(&format!(r"(?is)<{tag}\b.*?</{tag}>")).unwrap())
        .collect()
});
static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(p|div|li|tr|h[1-6]|pre|section|article)>").unwrap());
static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<li\b[^>]*>").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static ENTITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&(#x[0-9a-f]+|#\d+|\w+);").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t]+").unwrap());
static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n\s*").unwrap());

/// HTML as readable text: no scripts, styles or tags, entities decoded, blank runs collapsed.
pub fn text(html: &str) -> String {
    let mut out = html.to_string();
    for cut in CUT.iter() {
        out = cut.replace_all(&out, "").into_owned();
    }
    let out = BREAK.replace_all(&out, "\n");
    let out = ITEM.replace_all(&out, "- ");
    let out = TAG.replace_all(&out, "");
    let out = ENTITY.replace_all(&out, |found: &regex::Captures| {
        let name = &found[1];
        let code = match name.strip_prefix('#') {
            Some(number) => match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            },
            None => match name.to_ascii_lowercase().as_str() {
                "amp" => Some('&' as u32),
                "lt" => Some('<' as u32),
                "gt" => Some('>' as u32),
                "quot" => Some('"' as u32),
                "apos" => Some('\'' as u32),
                "nbsp" => Some(' ' as u32),
                "mdash" => Some('—' as u32),
                "ndash" => Some('–' as u32),
                "hellip" => Some('…' as u32),
                "copy" => Some('©' as u32),
                _ => None,
            },
        };
        code.and_then(char::from_u32).map_or(found[0].to_string(), String::from)
    });
    let out = SPACES.replace_all(&out, " ");
    BLANKS.replace_all(&out, "\n\n").trim().to_string()
}

pub(crate) struct Page {
    status: u16,
    url: reqwest::Url,
    kind: String,
    pub(crate) body: Vec<u8>,
    cut: bool,
}

/// Downloads `href`, following redirects itself so each new host is checked; at most 2 MiB.
/// With `form`, the first request posts it as a form; a redirect is followed with a plain GET.
pub(crate) async fn download(href: &str, mut form: Option<&str>) -> Result<Page, String> {
    let mut url = reqwest::Url::parse(href).map_err(|_| "url must be an absolute http or https address".to_string())?;
    for _ in 0..=REDIRECTS {
        if !["http", "https"].contains(&url.scheme()) {
            return Err("only http and https addresses".into());
        }
        let host = url.host_str().ok_or("url has no host")?.to_string();
        let address = reach(&host, url.port_or_known_default().unwrap_or(443)).await?;
        // A client of its own for the hop: it can connect only to the address just checked,
        // follows no redirect by itself and ignores proxy settings.
        let client = reqwest::Client::builder()
            .resolve(host.trim_start_matches('[').trim_end_matches(']'), address)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(30))
            .user_agent("ask (https://github.com/arocomputer/ask)")
            .build()
            .map_err(|e| e.to_string())?;
        let request = match form.take() {
            Some(form) => client
                .post(url.clone())
                .header("content-type", "application/x-www-form-urlencoded")
                .body(form.to_string()),
            None => client.get(url.clone()),
        };
        let mut reply = request
            .header("accept", "text/html, text/plain, application/json, */*;q=0.5")
            .send()
            .await
            .map_err(|e| format!("{host}: {e}"))?;
        let status = reply.status().as_u16();
        if (300..400).contains(&status)
            && let Some(to) = reply.headers().get("location").and_then(|l| l.to_str().ok())
        {
            url = url.join(to).map_err(|_| format!("a redirect to {to} is not an address"))?;
            continue;
        }
        let kind = reply
            .headers()
            .get("content-type")
            .and_then(|t| t.to_str().ok())
            .unwrap_or("")
            .to_string();
        let (mut body, mut cut) = (Vec::new(), false);
        while let Some(chunk) = reply.chunk().await.map_err(|e| format!("{host}: {e}"))? {
            if body.len() + chunk.len() > DOWNLOAD {
                cut = true;
                break;
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(Page {
            status,
            url,
            kind,
            body,
            cut,
        });
    }
    Err(format!("more than {REDIRECTS} redirects"))
}

pub async fn run(input: &Value) -> Result<String, String> {
    let page = download(input.get("url").and_then(Value::as_str).unwrap_or("").trim(), None).await?;
    let kind = page.kind.to_ascii_lowercase();
    let textual = kind.starts_with("text/") || ["json", "xml", "javascript", "yaml"].iter().any(|k| kind.contains(k));
    if !textual && page.body.contains(&0) {
        let what = if page.kind.is_empty() { "binary content" } else { &page.kind };
        return Ok(format!("{} {}\n{what}, {} bytes; not text", page.status, page.url, page.body.len()));
    }
    let raw = String::from_utf8_lossy(&page.body);
    let all: Vec<char> = if kind.contains("html") {
        text(&raw).chars().collect()
    } else {
        raw.chars().collect()
    };
    let from = (input.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize).min(all.len());
    let out: String = all[from..].iter().take(TEXT).collect();
    let rest = all.len() - from - out.chars().count();
    let more = if rest > 0 {
        format!(
            "\n\n[{rest} more characters; fetch again with offset {} to read on]",
            all.len() - rest
        )
    } else if page.cut {
        "\n\n[the download stopped at 2 MiB]".to_string()
    } else {
        String::new()
    };
    let place = if from > 0 {
        format!(" (from character {from} of {})", all.len())
    } else {
        String::new()
    };
    Ok(format!("{} {}{place}\n\n{out}{more}", page.status, page.url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_on_the_public_internet_pass() {
        for private in [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "192.168.1.1",
            "172.20.0.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b:1::1",
            "2002:7f00:1::",
            "2001:0:4136:e378::1",
            "2001:db8::1",
            "ff02::1",
            "100::1",
        ] {
            assert!(!public(private.parse().unwrap()), "{private}");
        }
        for open in [
            "93.184.216.34",
            "1.1.1.1",
            "2606:4700:4700::1111",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
            "2002:101:101::",
        ] {
            assert!(public(open.parse().unwrap()), "{open}");
        }
    }

    #[tokio::test]
    async fn a_page_on_this_machine_or_in_another_scheme_is_refused() {
        for (url, why) in [
            ("http://127.0.0.1:9/", "private address"),
            ("http://[::1]/", "private address"),
            ("http://localhost/", "private address"),
            ("file:///etc/passwd", "only http and https"),
            ("not a url", "absolute http or https"),
        ] {
            let refused = run(&json!({ "url": url })).await.unwrap_err();
            assert!(refused.contains(why), "{url}: {refused}");
        }
    }

    #[test]
    fn html_becomes_text() {
        let html = "<html><head><title>T</title><style>p{}</style></head><body><h1>Ports</h1><script>x()</script><p>Dev &amp; test use&nbsp;<b>7341</b>.</p><ul><li>one</li><li>two &#8212; &#x2014;</li></ul></body></html>";
        assert_eq!(text(html), "Ports\nDev & test use 7341.\n- one\n- two — —");
        assert_eq!(text("a &nope; &#xD800; b"), "a &nope; &#xD800; b");
    }
}
