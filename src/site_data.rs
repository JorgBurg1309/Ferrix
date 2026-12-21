// SPDX-License-Identifier: GPL-3.0-or-later
//! Cookies and site data per site (Settings > Cookies and site data): grouping the
//! cookie store by site, and which cookies and origins belong to a site.

/// The site a cookie domain belongs to (".www.a.test" -> "a.test").
pub fn site_of_domain(domain: &str) -> String {
    let d = domain.trim_start_matches('.').to_ascii_lowercase();
    d.strip_prefix("www.").unwrap_or(&d).to_string()
}

/// One row of the list: a site and how many cookies it has.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SiteEntry {
    pub site: String,
    pub cookies: usize,
}

/// Group cookies (by their domain) into sites, most cookies first, then by name.
pub fn group(domains: &[String]) -> Vec<SiteEntry> {
    let mut map: std::collections::BTreeMap<String, usize> = Default::default();
    for d in domains {
        let s = site_of_domain(d);
        if !s.is_empty() {
            *map.entry(s).or_default() += 1;
        }
    }
    let mut v: Vec<SiteEntry> = map
        .into_iter()
        .map(|(site, cookies)| SiteEntry { site, cookies })
        .collect();
    v.sort_by(|a, b| b.cookies.cmp(&a.cookies).then(a.site.cmp(&b.site)));
    v
}

/// Whether a cookie with this domain belongs to `site` (its own cookies and those of
/// its subdomains).
pub fn belongs(site: &str, cookie_domain: &str) -> bool {
    let d = site_of_domain(cookie_domain);
    d == site || d.ends_with(&format!(".{site}"))
}

/// The origins whose storage (local storage, IndexedDB, cache storage...) to clear for a
/// site: its usual origins plus those of `visited` addresses (history, open tabs) that
/// belong to it (other ports, subdomains).
pub fn origins(site: &str, visited: &[&str]) -> Vec<String> {
    let mut v = Vec::new();
    for scheme in ["https", "http"] {
        v.push(format!("{scheme}://{site}"));
        v.push(format!("{scheme}://www.{site}"));
    }
    for url in visited {
        if let Ok(u) = url::Url::parse(url)
            && let Some(host) = u.host_str()
            && belongs(site, host)
        {
            let o = u.origin().ascii_serialization();
            if !v.contains(&o) {
                v.push(o);
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_site() {
        let d: Vec<String> = [
            ".a.test",
            "www.a.test",
            "a.test",
            "b.test",
            ".WWW.B.test",
            "c.test",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        assert_eq!(
            group(&d),
            vec![
                SiteEntry {
                    site: "a.test".into(),
                    cookies: 3
                },
                SiteEntry {
                    site: "b.test".into(),
                    cookies: 2
                },
                SiteEntry {
                    site: "c.test".into(),
                    cookies: 1
                },
            ]
        );
    }

    #[test]
    fn membership_and_origins() {
        assert!(belongs("a.test", ".a.test"));
        assert!(belongs("a.test", "www.a.test"));
        assert!(belongs("a.test", "shop.a.test"));
        assert!(!belongs("a.test", "nota.test"));
        assert!(!belongs("a.test", "a.test.evil"));
        assert_eq!(origins("a.test", &[])[0], "https://a.test");
        let o = origins(
            "localhost",
            &[
                "http://localhost:8765/x",
                "http://other:1/",
                "https://shop.localhost/",
            ],
        );
        assert!(o.contains(&"http://localhost".to_string()));
        assert!(o.contains(&"http://localhost:8765".to_string()));
        assert!(o.contains(&"https://shop.localhost".to_string()));
        assert!(!o.iter().any(|x| x.contains("other")));
    }
}
