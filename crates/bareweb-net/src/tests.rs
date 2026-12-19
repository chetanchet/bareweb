use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::client::HttpClient;
use crate::cookies::{CookieJar, SameSite};
use crate::error::NetError;
use crate::privacy::PrivacyPolicy;
use crate::url::{encode_form, percent_decode, percent_encode, same_site, Url};

fn spawn_mock_server<F>(handler: F) -> (String, thread::JoinHandle<()>)
where
    F: FnOnce(String) -> Vec<u8> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().unwrap();
    let base = format!("http://127.0.0.1:{}", addr.port());
    let handle = thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept");
        let req = read_http_request(&mut sock);
        let resp = handler(req);
        let _ = sock.write_all(&resp);
        let _ = sock.flush();
    });
    (base, handle)
}

fn spawn_multi_mock_server<F>(max_conns: usize, handler: F) -> (String, thread::JoinHandle<()>)
where
    F: Fn(usize, String) -> Vec<u8> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let addr = listener.local_addr().unwrap();
    let base = format!("http://127.0.0.1:{}", addr.port());
    let handle = thread::spawn(move || {
        for i in 0..max_conns {
            let Ok((mut sock, _)) = listener.accept() else {
                break;
            };
            let req = read_http_request(&mut sock);
            let resp = handler(i, req);
            let _ = sock.write_all(&resp);
            let _ = sock.flush();
        }
    });
    (base, handle)
}

fn read_http_request(sock: &mut std::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut content_len = 0usize;
    let mut header_end = None;
    loop {
        let n = match sock.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none() {
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = Some(pos + 4);
                let hdrs = String::from_utf8_lossy(&buf[..pos]);
                for line in hdrs.lines() {
                    if let Some((k, v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(end) = header_end {
            if buf.len() >= end + content_len {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[test]
fn url_parsing_ipv4_ipv6_and_join() {
    let u = Url::parse("https://Example.COM:8443/a/b/c?x=1&y=2#sec").unwrap();
    assert_eq!(u.scheme, "https");
    assert_eq!(u.host, "example.com");
    assert_eq!(u.effective_port(), 8443);
    assert_eq!(u.host_header(), "example.com:8443");
    assert_eq!(u.request_target(), "/a/b/c?x=1&y=2");
    assert_eq!(u.origin(), "https://example.com:8443");
    assert_eq!(u.without_fragment(), "https://example.com:8443/a/b/c?x=1&y=2");

    let joined = u.join("../d/./e?z=3").unwrap();
    assert_eq!(joined.to_string(), "https://example.com:8443/a/d/e?z=3");

    let v6 = Url::parse("http://[::1]:8080/test").unwrap();
    assert!(v6.is_ipv6);
    assert!(v6.is_local_host());
    assert_eq!(v6.host_header(), "[::1]:8080");
    assert_eq!(v6.connect_addr(), "[::1]:8080");

    let v4_local = Url::parse("http://127.0.0.1/hello").unwrap();
    assert!(v4_local.is_local_host());

    let userinfo = Url::parse("https://secret:pass@example.org/path").unwrap();
    assert_eq!(userinfo.host, "example.org");
    assert_eq!(userinfo.to_string(), "https://example.org/path");

    assert!(Url::parse("https://[::1/bad").is_err());
    assert!(Url::parse("https://example.com/\r\nInjected: 1").is_err());
}

#[test]
fn same_site_and_encoding_helpers() {
    assert!(same_site("a.example.com", "b.example.com"));
    assert!(!same_site("example.com", "evil.com"));
    assert!(same_site("news.bbc.co.uk", "static.bbc.co.uk"));
    assert!(!same_site("a.co.uk", "b.co.uk"));

    let encoded = encode_form(&[("q".into(), "hello world&x=1".into())]);
    assert_eq!(encoded, "q=hello%20world%26x%3D1");
    assert_eq!(percent_decode(&percent_encode("a b/c?d")), "a b/c?d");
}

#[test]
fn privacy_blocklist_and_hosts_file() {
    let mut policy = PrivacyPolicy::default();
    assert!(policy.is_blocked_domain("google-analytics.com"));
    assert!(policy.is_blocked_domain("ssl.google-analytics.com"));
    assert!(policy.is_blocked_domain("stats.g.doubleclick.net"));
    assert!(policy.is_blocked_domain("connect.facebook.net"));
    assert!(!policy.is_blocked_domain("notgoogle-analytics.com"));
    assert!(!policy.is_blocked_domain("example.org"));

    let tmp_path = std::env::temp_dir().join(format!(
        "bareweb_hosts_test_{}",
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
    ));
    fs::write(
        &tmp_path,
        "# comment\n0.0.0.0 tracker.test\n127.0.0.1 localhost\n127.0.0.1 ads.example.net # inline\nbare-domain.test\n",
    )
    .unwrap();
    let added = policy.load_hosts_file(&tmp_path).unwrap();
    let _ = fs::remove_file(&tmp_path);
    assert_eq!(added, 3);
    assert!(policy.is_blocked_domain("tracker.test"));
    assert!(policy.is_blocked_domain("sub.ads.example.net"));
    assert!(policy.is_blocked_domain("bare-domain.test"));
    assert!(!policy.is_blocked_domain("localhost"));
}

#[test]
fn tracking_param_stripping() {
    let policy = PrivacyPolicy::default();
    let url = Url::parse(
        "https://example.org/page?utm_source=news&keep=1&gclid=abc&fbclid=xyz&utm_medium=email&ref_src=tw&msclkid=99&ok=2#frag",
    )
    .unwrap();
    let (clean, removed) = policy.strip_tracking_params(&url);
    assert_eq!(removed, 6);
    assert_eq!(clean.to_string(), "https://example.org/page?keep=1&ok=2#frag");

    let all_tracking = Url::parse("https://example.org/?utm_campaign=x&fbclid=y").unwrap();
    let (clean2, removed2) = policy.strip_tracking_params(&all_tracking);
    assert_eq!(removed2, 2);
    assert_eq!(clean2.to_string(), "https://example.org/");
}

#[test]
fn cookie_jar_attributes_and_third_party_blocking() {
    let mut jar = CookieJar::new();
    let site = Url::parse("https://example.org/app/home").unwrap();
    let sub = Url::parse("https://sub.example.org/app/settings").unwrap();
    let third = Url::parse("https://tracker.other/pixel").unwrap();
    let http_site = Url::parse("http://example.org/app/home").unwrap();
    let now = 1_700_000_000i64;

    // First-party accepted
    assert!(jar.set_cookie_at(
        "sid=abc123; Path=/app; Secure; HttpOnly; SameSite=Strict",
        &site,
        "example.org",
        true,
        now,
    ));
    // Domain cookie accepted for subdomain
    assert!(jar.set_cookie_at(
        "theme=dark; Domain=.example.org; Path=/; Max-Age=3600",
        &site,
        "example.org",
        true,
        now,
    ));
    // Third-party rejected
    assert!(!jar.set_cookie_at(
        "uid=999; Path=/",
        &third,
        "example.org",
        true,
        now,
    ));
    // Foreign domain spoofing rejected
    assert!(!jar.set_cookie_at(
        "evil=1; Domain=other.com",
        &site,
        "example.org",
        true,
        now,
    ));

    // HTTPS matching (longer path `/app` comes before `/`)
    assert_eq!(
        jar.cookie_header_for_at(&site, "example.org", true, true, now),
        Some("sid=abc123; theme=dark".to_string())
    );
    // HTTP excludes `Secure` cookie
    assert_eq!(
        jar.cookie_header_for_at(&http_site, "example.org", true, true, now),
        Some("theme=dark".to_string())
    );
    // Subdomain gets Domain cookie, not host-only `sid`
    assert_eq!(
        jar.cookie_header_for_at(&sub, "example.org", true, true, now),
        Some("theme=dark".to_string())
    );
    // Third-party request gets no cookies
    assert_eq!(
        jar.cookie_header_for_at(&third, "example.org", false, true, now),
        None
    );
    // SameSite stored correctly
    assert_eq!(jar.cookies()[0].same_site, SameSite::Strict);
    // Expired after Max-Age
    assert_eq!(
        jar.cookie_header_for_at(&site, "example.org", true, true, now + 4000),
        Some("sid=abc123".to_string())
    );
    // Expires HTTP date parsing & Max-Age=0 deletion
    assert!(jar.set_cookie_at(
        "old=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
        &site,
        "example.org",
        true,
        now,
    ));
    assert!(jar.set_cookie_at(
        "sid=; Path=/app; Max-Age=0",
        &site,
        "example.org",
        true,
        now,
    ));
    assert_eq!(jar.len(), 0);
}

#[test]
fn mock_get_privacy_headers_and_param_stripping() {
    let (base, handle) = spawn_mock_server(|req| {
        let lower = req.to_ascii_lowercase();
        assert!(req.starts_with("GET /hello?keep=1 HTTP/1.1\r\n"), "req={}", req);
        assert!(lower.contains("dnt: 1\r\n"));
        assert!(lower.contains("sec-gpc: 1\r\n"));
        assert!(lower.contains("accept-encoding: identity\r\n"));
        assert!(lower.contains("user-agent: bareweb/"));
        assert!(!lower.contains("utm_source"));
        assert!(!lower.contains("gclid"));
        b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: 13\r\n\r\n<h1>Hi!</h1>\n".to_vec()
    });

    let mut client = HttpClient::new(PrivacyPolicy::default());
    let resp = client
        .get(&format!("{}/hello?utm_source=x&keep=1&gclid=y", base))
        .unwrap();
    handle.join().unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.text(), "<h1>Hi!</h1>\n");
    assert_eq!(resp.content_type, "text/html; charset=utf-8");
    assert_eq!(client.stats.stripped_params, 2);
}

#[test]
fn mock_post_form_and_cookies() {
    let (base, handle) = spawn_multi_mock_server(2, |i, req| {
        if i == 0 {
            assert!(req.starts_with("POST /login HTTP/1.1\r\n"));
            assert!(req.to_ascii_lowercase().contains("content-type: application/x-www-form-urlencoded"));
            assert!(req.ends_with("user=alice&msg=hello%20world"));
            b"HTTP/1.1 200 OK\r\nSet-Cookie: sess=tok42; Path=/; HttpOnly\r\nContent-Length: 2\r\n\r\nok".to_vec()
        } else {
            assert!(req.to_ascii_lowercase().contains("cookie: sess=tok42\r\n"), "req={}", req);
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nauth".to_vec()
        }
    });

    let mut client = HttpClient::new(PrivacyPolicy::default());
    let r1 = client
        .post_form(
            &format!("{}/login", base),
            &[("user".into(), "alice".into()), ("msg".into(), "hello world".into())],
        )
        .unwrap();
    assert_eq!(r1.text(), "ok");
    let r2 = client.get(&format!("{}/dashboard", base)).unwrap();
    assert_eq!(r2.text(), "auth");
    handle.join().unwrap();
}

#[test]
fn mock_chunked_and_eof_bodies() {
    let (base, handle) = spawn_multi_mock_server(2, |i, _| {
        if i == 0 {
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/plain\r\n\r\n5;ext=1\r\nHello\r\n7\r\n World!\r\n0\r\nX-Trailer: ok\r\n\r\n".to_vec()
        } else {
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\neof-body".to_vec()
        }
    });

    let mut client = HttpClient::new(PrivacyPolicy::default());
    let r1 = client.get(&format!("{}/chunked", base)).unwrap();
    assert_eq!(r1.text(), "Hello World!");
    let r2 = client.get(&format!("{}/eof", base)).unwrap();
    assert_eq!(r2.text(), "eof-body");
    handle.join().unwrap();
}

#[test]
fn mock_redirects_post_to_get_and_tracker_blocking() {
    let (base, handle) = spawn_multi_mock_server(2, |i, req| {
        if i == 0 {
            assert!(req.starts_with("POST /submit HTTP/1.1\r\n"));
            b"HTTP/1.1 302 Found\r\nLocation: /done\r\nContent-Length: 0\r\n\r\n".to_vec()
        } else {
            assert!(req.starts_with("GET /done HTTP/1.1\r\n"));
            assert!(req.to_ascii_lowercase().contains("referer:"));
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone".to_vec()
        }
    });
    let mut client = HttpClient::new(PrivacyPolicy::default());
    let r = client
        .post_form(&format!("{}/submit", base), &[("a".into(), "1".into())])
        .unwrap();
    assert_eq!(r.text(), "done");
    assert!(r.url.ends_with("/done"));
    handle.join().unwrap();

    // Redirect to tracker must be blocked before any DNS/TCP connection.
    let (base2, handle2) = spawn_mock_server(|_| {
        b"HTTP/1.1 302 Found\r\nLocation: https://google-analytics.com/collect\r\nContent-Length: 0\r\n\r\n".to_vec()
    });
    let err = client.get(&format!("{}/redir", base2)).unwrap_err();
    handle2.join().unwrap();
    assert!(matches!(err, NetError::Blocked(_)), "got {:?}", err);
    assert_eq!(client.stats.blocked_requests, 1);
}

#[test]
fn cross_origin_referer_suppression() {
    let (base_a, handle_a) = spawn_mock_server(|_| {
        b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\na".to_vec()
    });
    let (base_b, handle_b) = spawn_mock_server(|req| {
        // Different port = different origin -> Referer MUST be suppressed.
        assert!(
            !req.to_ascii_lowercase().contains("\r\nreferer:"),
            "cross-origin Referer leaked: {}",
            req
        );
        b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nb".to_vec()
    });

    let mut client = HttpClient::new(PrivacyPolicy::default());
    let _ = client.get(&format!("{}/page-a", base_a)).unwrap();
    handle_a.join().unwrap();
    let _ = client
        .fetch_subresource(&format!("{}/style.css", base_b), Some(&format!("{}/page-a", base_a)))
        .unwrap();
    handle_b.join().unwrap();
}

#[test]
fn response_size_cap_enforced() {
    let (base, handle) = spawn_mock_server(|_| {
        let body = vec![b'x'; 2048];
        let mut resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len())
            .into_bytes();
        resp.extend_from_slice(&body);
        resp
    });
    let mut policy = PrivacyPolicy::default();
    policy.max_response_bytes = 512;
    let mut client = HttpClient::new(policy);
    let err = client.get(&format!("{}/big", base)).unwrap_err();
    handle.join().unwrap();
    assert!(matches!(err, NetError::ResponseTooLarge(512)), "got {:?}", err);
}

#[test]
fn https_only_blocks_non_local_http() {
    let mut client = HttpClient::new(PrivacyPolicy::default());
    let err = client.get("http://example.com/").unwrap_err();
    assert!(matches!(err, NetError::DisallowedScheme(_)), "got {:?}", err);
}

#[test]
fn file_and_data_urls() {
    let tmp_path = std::env::temp_dir().join(format!(
        "bareweb_file_test_{}.html",
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
    ));
    fs::write(&tmp_path, "<p>Local File</p>").unwrap();

    let mut client = HttpClient::new(PrivacyPolicy::default());
    let r = client.get(&format!("file://{}", tmp_path.display())).unwrap();
    let _ = fs::remove_file(&tmp_path);
    assert_eq!(r.status, 200);
    assert_eq!(r.text(), "<p>Local File</p>");
    assert!(r.content_type.starts_with("text/html"));

    assert!(client.get("file:///nonexistent/bareweb_missing.html").is_err());

    let d1 = client.get("data:text/html,%3Ch1%3EHello%3C%2Fh1%3E").unwrap();
    assert_eq!(d1.text(), "<h1>Hello</h1>");
    assert_eq!(d1.content_type, "text/html");

    let d2 = client
        .get("data:text/plain;charset=utf-8;base64,QmFyZVdlYg==")
        .unwrap();
    assert_eq!(d2.text(), "BareWeb");
    assert_eq!(d2.content_type, "text/plain;charset=utf-8");

    assert!(client.get("data:text/plain;base64,%%%invalid%%%").is_err());
}

#[test]
fn mock_too_many_redirects_and_no_referrer_policy() {
    let (base, handle) = spawn_multi_mock_server(3, |_, _| {
        b"HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n".to_vec()
    });
    let mut policy = PrivacyPolicy::default();
    policy.max_redirects = 2;
    let mut client = HttpClient::new(policy);
    let err = client.get(&format!("{}/loop", base)).unwrap_err();
    handle.join().unwrap();
    assert!(matches!(err, NetError::TooManyRedirects(2)), "got {:?}", err);

    let (base2, handle2) = spawn_multi_mock_server(2, |i, req| {
        if i == 0 {
            b"HTTP/1.1 302 Found\r\nReferrer-Policy: no-referrer\r\nLocation: /target\r\nContent-Length: 0\r\n\r\n".to_vec()
        } else {
            assert!(!req.to_ascii_lowercase().contains("\r\nreferer:"), "referer leaked: {}", req);
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_vec()
        }
    });
    let mut client2 = HttpClient::new(PrivacyPolicy::default());
    let resp = client2.get(&format!("{}/start", base2)).unwrap();
    handle2.join().unwrap();
    assert_eq!(resp.text(), "ok");
}
