//! Gets what the sites publish. Only from the addresses of [`SITES`]: no address comes from the
//! user or from a file.

use moonkale_learning::items::{read_page, read_site, ItemPage, Site, MAX_BYTES};
use reqwest::{Client, StatusCode, Url};
use sha2::{Digest, Sha256};

const ORIGIN: &str = "https://mathstruct.org";

/// The sites that may publish items; one that does turns up by itself.
pub const SITES: [&str; 7] = [
    "mathstruct.org/CategoryTheory-ML-Wiki",
    "mathstruct.org/Lenticulum.jl",
    "mathstruct.org/LenticulumLM",
    "mathstruct.org/Sophia",
    "mathstruct.org/Moonkale",
    "mathstruct.org/FiniteFields",
    "mathstruct.org",
];

/// Where a site or a page is, with `more` after it.
pub fn address(id: &str, more: &[&str]) -> Result<Url, String> {
    let mut url = Url::parse(ORIGIN).expect("a constant");
    let path = id.strip_prefix("mathstruct.org").ok_or("an unknown site")?;
    url.path_segments_mut()
        .expect("https has a path")
        .clear()
        .extend(path.split('/').filter(|s| !s.is_empty()))
        .extend(more);
    Ok(url)
}

fn client() -> Result<Client, String> {
    let builder = Client::builder();
    #[cfg(not(target_arch = "wasm32"))]
    let builder = builder
        .https_only(true)
        .timeout(std::time::Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::custom(|to| {
            let there = to.url().host_str() == Some("mathstruct.org");
            if there && to.previous().len() < 5 {
                to.follow()
            } else {
                to.stop()
            }
        }));
    builder.build().map_err(|e| e.to_string())
}

/// `None` if there is no such file.
async fn get(client: &Client, url: Url) -> Result<Option<String>, String> {
    let at = url.path().to_string();
    let failed = |e: reqwest::Error| format!("{at}: {}", e.without_url());
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut answer = client.get(url).send().await.map_err(failed)?;
    if answer.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !answer.status().is_success() {
        return Err(format!("{at}: {}", answer.status()));
    }
    let too_large = || format!("{at}: too large");
    if answer
        .content_length()
        .is_some_and(|n| n > MAX_BYTES as u64)
    {
        return Err(too_large());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let bytes = {
        let mut bytes = Vec::new();
        while let Some(chunk) = answer.chunk().await.map_err(failed)? {
            if bytes.len() + chunk.len() > MAX_BYTES {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        bytes
    };
    #[cfg(target_arch = "wasm32")]
    let bytes = {
        let bytes = answer.bytes().await.map_err(failed)?.to_vec();
        if bytes.len() > MAX_BYTES {
            return Err(too_large());
        }
        bytes
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| format!("{at}: not UTF-8"))
}

/// A site's lists; `None` if it publishes no items.
pub async fn site(id: &str) -> Result<Option<Site>, String> {
    let client = client()?;
    let Some(list) = get(&client, address(id, &["static", "items.json"])?).await? else {
        return Ok(None);
    };
    let decks = get(&client, address(id, &["static", "decks.json"])?).await?;
    read_site(id, &list, decks.as_deref()).map(Some)
}

/// A page's items, and the hash of the file as it was got: while a site is being published its
/// list may be newer than its files, and the page is then got again next time.
pub async fn page(site: &str, page: &str, hash: &str) -> Result<(String, ItemPage), String> {
    let file = format!("{page}.json");
    let path: Vec<&str> = ["static", "items"]
        .into_iter()
        .chain(file.split('/'))
        .collect();
    let mut url = address(site, &path)?;
    url.query_pairs_mut().append_pair("v", hash);
    let text = get(&client()?, url)
        .await?
        .ok_or_else(|| format!("{page} is not there"))?;
    let digest = Sha256::digest(text.as_bytes());
    let hash = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    Ok((hash, read_page(page, &text)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_stay_on_the_site() {
        let of = |id: &str, more: &[&str]| address(id, more).map(String::from);
        assert_eq!(
            of("mathstruct.org/S", &["static", "items", "A b?.json"]).unwrap(),
            "https://mathstruct.org/S/static/items/A%20b%3F.json"
        );
        assert_eq!(
            of("mathstruct.org", &["x"]).unwrap(),
            "https://mathstruct.org/x"
        );
        assert_eq!(
            of("mathstruct.org@evil.org/S", &["..", "x"]).unwrap(),
            "https://mathstruct.org/@evil.org/S/x"
        );
        assert!(of("evil.org/S", &[]).is_err());
    }
}
