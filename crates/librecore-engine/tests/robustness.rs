// SPDX-License-Identifier: GPL-3.0-only
//! Cross-crate adversarial and malformed-input robustness regression suite.

use librecore_engine::BrowserSession;
use librecore_net::{Cookie, CookieJar, Origin, Url, UrlError};

#[test]
fn hostile_html_css_and_js_inputs_never_panic_and_keep_valid_dom() {
    let hostile_pages = [
        "<!doctype html PUBLIC \"a><style>div{{{color:red;</style><script>while(true){}</script>",
        "<table><tbody>\n<!--x--><tr><br><p>a<div>b</div></p></tr></tbody></table>",
        "</p title=\"abc></p =\"x><b>ok</b>\"><script><!--><script>1</script>2</script>",
        "<div><script>const a = []; a[999999] = 1;</script></div>",
        "<style>@media (min-width: 1px) { /* unterminated</style><p>after</p>",
        "<script>function f(){return f();} f();</script>",
        "<script>\"unterminated string</script>",
    ];

    let mut session = BrowserSession::new();
    for (idx, html) in hostile_pages.iter().enumerate() {
        let url = format!("https://untrusted-{idx}.example/page");
        let page = session
            .load_html(&url, html)
            .expect("hostile page must not fail fatally");
        assert_eq!(page.tree.validate_invariants(), Ok(()));
        let _ = session.render(120, 80, 0.0);
    }
}

#[test]
fn deeply_nested_html_parses_layouts_and_renders_without_stack_overflow() {
    let mut html = String::with_capacity(2_000 * 11);
    for _ in 0..2_000 {
        html.push_str("<div>");
    }
    html.push_str("deep");
    for _ in 0..2_000 {
        html.push_str("</div>");
    }

    let mut session = BrowserSession::new();
    let page = session
        .load_html("https://deep.example/", &html)
        .expect("deep html parses cleanly");
    assert_eq!(page.tree.validate_invariants(), Ok(()));
    assert!(session.render(200, 200, 0.0).is_some());
}

#[test]
fn handles_massive_attribute_list_and_entity_spam() {
    let mut html = String::from("<div");
    for i in 0..1_000 {
        html.push_str(&format!(" a{i}=\"v{i}\""));
    }
    html.push('>');
    html.push_str(&"& ".repeat(2_000));
    html.push_str("</div>");

    let mut session = BrowserSession::new();
    let page = session
        .load_html("https://attrs.example/", &html)
        .expect("large attribute/entity input parses");
    assert_eq!(page.tree.validate_invariants(), Ok(()));
}

#[test]
fn url_and_cookie_boundaries_resist_confusion_attacks() {
    assert_eq!(
        Url::parse("https://admin:secret@evil.example/"),
        Err(UrlError::UserInfoForbidden)
    );
    assert_eq!(
        Url::parse("http://example.com:0/"),
        Err(UrlError::InvalidPort)
    );
    assert_eq!(
        Url::parse("https://example.com/a/../../etc/passwd")
            .unwrap()
            .path,
        "/etc/passwd"
    );
    assert_eq!(
        Url::parse("javascript:alert(1)").unwrap().origin(),
        Origin::Opaque
    );

    let mut jar = CookieJar::new();
    jar.insert(Cookie {
        name: "auth".to_owned(),
        value: "secret".to_owned(),
        host: "bank.example".to_owned(),
        path: "/api".to_owned(),
        secure: true,
        http_only: true,
    });
    assert!(jar
        .matching(&Url::parse("https://bank.example/api2").unwrap(), false)
        .is_empty());
    assert!(jar
        .matching(&Url::parse("https://bank.example/api/v1").unwrap(), true)
        .is_empty());
    assert_eq!(
        jar.matching(&Url::parse("https://bank.example/api/v1").unwrap(), false)
            .len(),
        1
    );
}
